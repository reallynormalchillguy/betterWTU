"""Nikon Z simulada para probar el motor. Imita lo visto en los informes de una ZR real
(firmware 2.0); no demuestra cómo se comporta una cámara de verdad."""
import socket, struct, threading, time
import numpy as np

def pstr(t): return b"\0" if not t else bytes([len(t)+1])+(t+"\0").encode("utf-16-le")
def arr(f,l): return struct.pack("<I",len(l))+struct.pack("<%d%s"%(len(l),f),*l)
CABECERA={"JPG":b"\xff\xd8\xff\xe1","NEF":b"MM\0*","MP4":b"\0\0\0\x18ftypmp42","MOV":b"\0\0\0\x18ftypqt  ","R3D":b"\0\0\0\0RED1"}
def contenido(nombre,desde,n):
    """Bytes distintos en cada posición y en cada archivo."""
    s=sum(nombre.encode())*7919; b0=desde//8; b1=(desde+n+7)//8
    d=(np.arange(b0,b1,dtype=np.uint64)*np.uint64(0x9E3779B97F4A7C15)+np.uint64(s)).astype("<u8").tobytes()[desde%8:][:n]
    c=CABECERA.get(nombre.rsplit(".")[-1],b"")
    return (c[desde:]+d[len(c)-desde:])[:n] if desde<len(c) else d
PARTES={0x101B,0x9431}
EMPAREJANDO=[0x1001,0x1002,0x1003,0x935A,0x9439,0x9440,0x9441,0x9442,0x952B]
NORMAL=[0x1001,0x1002,0x1003,0x1004,0x1005,0x1007,0x1008,0x1009,0x100A,0x100B,0x1015,0x101B,0x9209,0x9421,0x9431,0x9435]
class Camara:
    def __init__(s,ip,modelo="ZR",serie="111",empareja=False,guids=None,lento=0.0):
        s.ip,s.modelo,s.serie,s.empareja,s.lento=ip,modelo,serie,empareja,lento
        s.guids=guids        # None = acepta a cualquiera
        s.niega_modo=False; s.pregunta_en_espera=False
        s.niega=False        # como la Z6 original por Wi-Fi: enseña la lista, pero no los archivos
        s.cola=[]; s.libres=set(); s.enviadas=[]; s.colgada=False; s.esperando=False   # envíos: por mandar, abiertos y confirmados
        s.interrumpe=0       # cuántos envíos cortará: hasta volver a conectar, no se recupera
        s.minis={}           # nombre -> JPEG
        s.arch={}            # (tarjeta, numero) -> (nombre, formato, tamaño, fecha)
        s.log=[]; s.errores=[]; s.grabando=False; s.tarjeta_mala=None; s.leidos=0; s.sesiones=0; s.despedidas=0
        s.vivos=[]; s.canales={}; s.n=0; s.abre_grabando=False; s.acepta=True; s.cerrojo=threading.Lock(); s.encender()
    def poner(s,tarjeta,num,nombre,tam,fecha="20261226T213000",avisar=True):
        f={"JPG":0x3801,"R3D":0xB202,"MP4":0xB982,"MOV":0x300D}.get(nombre[-3:],0x3000)
        s.arch[(tarjeta,num)]=(nombre,f,tam,fecha)
        if avisar: s.avisar(0x4002)
    def enviar(s,num,nombre,tam,**k):
        """Una foto marcada para enviar."""
        s.poner(1,num,nombre,tam,avisar=False,**k); s.cola.append(num); s.avisar(0x4002)
    def a_medias(s):
        k=next(iter(s.libres)); n,_,z,_=next(v for q,v in s.arch.items() if q[1]==k)
        return not any(isinstance(l,tuple) and l[1]==n and l[2]+4*2**20>=z for l in s.log)
    def avisar(s,codigo):
        for c in list(s.canales.values()):
            try: s.tx(c,8,struct.pack("<HII",codigo,0,0))
            except OSError: pass
    def encender(s):
        s.colgada=False
        s.srv=socket.socket(); s.srv.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); s.srv.bind((s.ip,15740)); s.srv.listen(16)
        threading.Thread(target=s.bucle,args=(s.srv,),daemon=True).start()
    def apagar(s):
        s.srv.shutdown(2); s.srv.close(); s.cortar()
    def cortar(s):
        for c in s.vivos:
            try: c.shutdown(2); c.close()
            except OSError: pass
        s.vivos=[]; s.canales={}
    def bucle(s,srv):
        while True:
            try: c,_=srv.accept()
            except OSError: return
            c.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1); s.vivos.append(c)
            threading.Thread(target=s.atender,args=(c,),daemon=True).start()
    def rx(s,c):
        def ex(n):
            b=b""
            while len(b)<n:
                x=c.recv(n-len(b))
                if not x: raise EOFError
                b+=x
            return b
        l,t=struct.unpack("<II",ex(8)); return t,ex(l-8)
    def tx(s,c,t,d=b""): c.sendall(struct.pack("<II",8+len(d),t)+d)
    def atender(s,c):
        num=None; cortado=False
        try:
            t,d=s.rx(c)
            if t==3:
                num=struct.unpack("<I",d)[0]; s.tx(c,4); s.canales[num]=c; s.tx(c,0x0D)
                t,_=s.rx(c); assert t==0x0E; s.log.append("probe")
                while True: s.rx(c)
            assert t==1; g=d[:16]
            if s.colgada: return
            if not s.empareja and s.guids is not None and g not in s.guids: s.tx(c,5,struct.pack("<I",1)); return
            s.n+=1; yo=s.n; app=cortado=False; s.sesiones+=1
            s.tx(c,2,struct.pack("<I",yo)+b"C"*16+"NIKON_ZR\0".encode("utf-16-le")+struct.pack("<I",0x10000))
            while True:
                t,d=s.rx(c)
                if t==0x0E: continue
                assert t==6; fase,op,tid=struct.unpack("<IHI",d[:10]); p=struct.unpack("<%dI"%((len(d)-10)//4),d[10:])
                s.log.append(op); r,dat=0x2001,None; assert fase==(2 if op==0x1016 else 1)
                if fase==2:
                    t,d=s.rx(c); assert t==9 and struct.unpack("<IQ",d)[0]==tid; largo=struct.unpack("<IQ",d)[1]; t,d=s.rx(c); assert t==12 and d[:4]==struct.pack("<I",tid) and len(d)-4==largo; llega=d[4:]
                if op not in (EMPAREJANDO if s.empareja else NORMAL if s.modelo=="ZR" else s.ordenes): s.errores.append(hex(op))
                if op==0x1002: r=0x200F if s.grabando and not s.abre_grabando else r
                elif op==0x1003: s.despedidas+=1; s.tx(c,7,struct.pack("<HI",0x2001,tid)); return
                elif op==0x1001:
                    o=EMPAREJANDO if s.empareja else NORMAL if s.modelo=="ZR" else s.ordenes
                    dat=struct.pack("<HIH",100,0xFFFFFFFF,110)+pstr("")+b"\0\0"+arr("H",o)+arr("H",[])*4+pstr("Nikon")+pstr(s.modelo)+pstr("V2.00")+pstr(s.serie)
                elif op==0x952B: dat=b"\4\0\0\0\1\6\5\2"
                elif op==0x935A:
                    assert p==(0x2001,); s.tx(c,7,struct.pack("<HI",r,tid))
                    if s.acepta:
                        time.sleep(.3); s.guids=(s.guids or set())|{g}; s.empareja=False; s.avisar(0x4008); time.sleep(.2)
                        s.srv.shutdown(2); s.srv.close(); time.sleep(2); s.encender()
                    continue
                elif op==0x1016: assert p==(0xD1F0,) and llega==b"\1"; r=0x200F if s.grabando else r; app=app or r==0x2001
                elif op==0x9010:
                    # Como la Z6 en OpenTether: se queda callada hasta que hay algo; si se corta ahí o a medias, no vuelve
                    assert p==(0x2001,)
                    if s.libres: s.enviadas+=sorted(s.libres); s.libres=set()
                    s.esperando=True; c.settimeout(.05); t0=time.time()
                    while not s.cola:
                        if time.time()-t0>1.5 and s.pregunta_en_espera: s.tx(c,0x0D); s.pregunta_en_espera=False
                        try:
                            if not c.recv(1,socket.MSG_PEEK): raise EOFError
                            t,_=s.rx(c); assert t==0x0E; s.log.append("sigo aquí")
                        except TimeoutError: pass
                        except (EOFError,OSError): s.colgada=True; raise EOFError
                    c.settimeout(None); s.esperando=False
                    k=s.cola.pop(0); s.libres={k}; n,_,z,fe=next(v for q,v in s.arch.items() if q[1]==k)
                    dat=b"\1"+struct.pack("<I",k)+pstr("DCIM/100NCZ_5/"+n)+struct.pack("<I",z)+pstr(fe)+pstr("")
                elif op==0x9435:
                    if s.grabando or s.niega_modo: r=0x200F
                    else: app=p[0]==1
                elif op==0x1015 and p==(0x5001,): dat=b"\x50"
                elif op==0x1015 and p==(0xD10C,): dat=b"\1"
                elif op==0x1005: dat=b"\0"*6+struct.pack("<QQ",512*10**9,(212 if p[0]==1 else 48)*10**9)+b"\0"*8
                elif op==0x1015: assert p==(0xD0A4,); dat=struct.pack("<I",(0x400 if s.grabando else 0) if app or s.modelo!="ZR" else 0x4000)
                elif op==0x1004: dat=arr("I",sorted({k[0]<<16|1 for k in s.arch})+[0x00090000])
                elif op==0x9209 and s.grabando and not app: r=0x200F
                elif op==0x9209: dat=arr("I",sorted({k[0] for k in s.arch}) or [0x10001])
                elif op==0x1007: dat=arr("I",[k[1] for k in s.arch if p[0] in (k[0],k[0]<<16|1)])
                else:
                    k=next((k for k in s.arch if k[1]==p[0]),None)
                    if k is None: r=0x2009
                    elif op==0x1008 and p[0] in s.libres and not s.a_medias(): r=0x200F   # la Z5 real no contesta por un archivo ya dado entero
                    elif (s.niega is True or s.niega=="sin modo" and not app) and p[0] not in s.libres and op in (0x1008,0x1009,0x100A,0x101B): r=0x200F
                    elif op==0x1008:
                        n,f,z,fe=s.arch[k]
                        dat=struct.pack("<IHHI",k[0],f,0,min(z,0xFFFFFFFF))+b"\0"*40+pstr(n)+pstr(fe)+pstr("")+pstr("")
                    elif op==0x100A:
                        dat=s.minis.get(s.arch[k][0])
                        if dat is None: r=0x2010
                    elif op==0x1009: n,_,z,_=s.arch[k]; dat=contenido(n,0,z); s.leidos+=z
                    elif op==0x9421: dat=struct.pack("<Q",s.arch[k][2])
                    elif op in PARTES:
                        n,f,z,_=s.arch[k]
                        if s.grabando: s.errores.append("leyó mientras grababa")
                        if s.interrumpe and p[1]>=4*2**20: s.interrumpe-=1; cortado=True
                        if cortado: r=0x201F
                        elif s.tarjeta_mala==k[0]: r=0x2002
                        else:
                            if op==0x101B: assert z<=0xFFFFFFFF; off,cnt=p[1],p[2]
                            else: off,cnt=p[1]|p[2]<<32,p[3]|p[4]<<32
                            if s.lento: time.sleep(s.lento*cnt/2**22)
                            dat=contenido(n,off,min(cnt,z-off)); s.leidos+=len(dat); s.log.append((op,n,off))
                    else: r=0x2005
                if dat is not None:
                    s.tx(c,9,struct.pack("<IQ",tid,len(dat))); m=len(dat)//2
                    s.tx(c,10,struct.pack("<I",tid)+dat[:m]); s.tx(c,12,struct.pack("<I",tid)+dat[m:])
                s.tx(c,7,struct.pack("<HI",r,tid))
        except (EOFError,OSError): pass
        except AssertionError as e: s.errores.append("assert línea %d"%e.__traceback__.tb_lineno)
        finally:
            # Si se pierde la conexión a medias se queda colgada. Si el corte lo hizo ella (0x201F), al volver a entrar lo ofrece otra vez (visto en la Z5 real)
            if cortado: s.cola[:0]=sorted(s.libres); s.libres=set()
            elif num is None and s.libres and s.a_medias(): s.colgada=True
            if num: s.canales.pop(num,None)
            try: c.close()
            except OSError: pass
