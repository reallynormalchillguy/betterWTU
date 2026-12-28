"""Pruebas del motor completo contra cámaras simuladas: python3 pruebas/probar.py [nombre...]"""
import hashlib, json, os, pathlib, shutil, signal, socket, struct, subprocess, sys, tempfile, threading, time
from zr_simulada import Camara, contenido, NORMAL, PARTES
EXE=str(pathlib.Path(__file__).parent.parent/"target/release/motor"); MB=2**20; PRUEBAS=[]
def prueba(f): PRUEBAS.append(f); return f
class Motor:
    def __init__(s,dir,*cams,extra=("--todo",),teclas=""):
        s.dir=dir; ips=[x for c in cams for x in ("--ip",c.ip)]
        s.p=subprocess.Popen([EXE,"--carpeta",dir+"/fotos","--datos",dir+"/datos",*extra,*ips],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
        s.t=""; threading.Thread(target=s._leer,daemon=True).start()
        if teclas: s.p.stdin.write(teclas.encode()); s.p.stdin.flush()
    def _leer(s):
        while (b:=os.read(s.p.stdout.fileno(),65536)): s.t+=b.decode("utf-8","replace")
    def escribir(s,t): s.p.stdin.write(t.encode()); s.p.stdin.flush()
    def espera(s,texto,veces=1,seg=25):
        fin=time.time()+seg
        while s.t.count(texto)<veces:
            assert time.time()<fin and s.p.poll() is None, f"no llega {texto!r}:\n{s.t[-1800:]}"
            time.sleep(.03)
    def parar(s):
        s.p.send_signal(signal.SIGINT); s.p.wait(15); time.sleep(.1); return s.p.returncode
def archivos(d): r=pathlib.Path(d+"/fotos"); return sorted(str(x.relative_to(r)) for x in r.rglob("*") if x.is_file())
def bien(d,ruta,nombre,tam):
    f=open(f"{d}/fotos/{ruta}","rb"); assert os.path.getsize(f.name)==tam
    for o in range(0,tam,8*MB): assert f.read(8*MB)==contenido(nombre,o,min(8*MB,tam-o)),f"{ruta} difiere cerca de {o}"
D="2026-12-26/"; Z5=[0x1001,0x1002,0x1003,0x1004,0x1007,0x1008,0x1009,0x1015,0x1016,0x101B,0x9010,0x9209,0x9421,0x9431]
@prueba
def emparejar_y_dos_tarjetas(d,ip):
    c=Camara(ip,serie="1234567",empareja=True,guids=set())
    c.poner(1,1,"DSC_0329.NEF",3*MB,"20261226T111338"); c.poner(2,101,"DSC_0329.NEF",3*MB,"20261226T111339")
    c.poner(1,2,"DSC_0328.R3D",28659642880,"20261226T110941"); c.poner(1,3,"DSC_0328.MP4",9*MB+3,"20261226T110941")
    c.poner(2,102,"SOLO_EN_2.JPG",100_001); c.poner(1,9,"DCIM",0)
    m=Motor(d,c,extra=()); m.espera("CÓDIGO"); m.escribir("s\n"); m.espera("Emparejada"); m.espera("primera vez"); m.escribir("\n"); m.espera("Todo al día: 3"); assert m.parar()==0
    assert archivos(d)==[D+"ZR/Fotos/DSC_0329.NEF",D+"ZR/Fotos/SOLO_EN_2.JPG",D+"ZR/Vídeo/DSC_0328.MP4"],archivos(d)
    bien(d,D+"ZR/Fotos/DSC_0329.NEF","DSC_0329.NEF",3*MB); bien(d,D+"ZR/Vídeo/DSC_0328.MP4","DSC_0328.MP4",9*MB+3)
    assert "DSC_0328.R3D se queda" in m.t and c.despedidas==1
    inf=open(d+"/datos/informe_motor.txt").read(); assert "1234567" not in inf and "1 6 5 2" not in inf and "1652" not in inf
    s=c.sesiones; m=Motor(d,c); m.espera("Todo al día. Esperando"); assert "CÓDIGO" not in m.t; m.parar(); assert c.sesiones==s+1; return c
@prueba
def codigo_distinto(d,ip):
    c=Camara(ip,empareja=True,guids=set()); m=Motor(d,c); m.espera("CÓDIGO"); m.escribir("n\n"); m.espera("cancelado"); m.parar(); assert 0x935A not in c.log; return c
@prueba
def la_foto_se_cuela(d,ip):
    c=Camara(ip,lento=.12); c.poner(1,1,"V.MOV",120*MB); m=Motor(d,c); m.espera("Conectada"); time.sleep(1.2)
    t=time.time(); c.poner(1,2,"F.NEF",5*MB); m.espera("Copiado F.NEF"); tardo=time.time()-t; assert "Copiado V.MOV" not in m.t and tardo<2,tardo
    m.espera("Todo al día"); m.parar(); assert "Sigo con V.MOV" in m.t; bien(d,D+"ZR/Vídeo/V.MOV","V.MOV",120*MB); bien(d,D+"ZR/Fotos/F.NEF","F.NEF",5*MB)
    assert c.leidos==125*MB,c.leidos/MB; return c
@prueba
def no_copia_mientras_graba(d,ip):
    c=Camara(ip,lento=.1); c.poner(1,1,"V.MOV",160*MB); m=Motor(d,c); m.espera("Conectada"); time.sleep(.8)
    # la cámara tarda en enterarse el motor hasta 1,5 s: durante ese margen no cuenta como error
    viejo=c.errores; c.grabando=True; m.espera("Grabando"); c.errores.clear(); n=c.leidos; time.sleep(3); assert c.leidos==n and not c.errores,c.errores
    c.poner(1,2,"N.R3D",10**9,avisar=False); c.poner(1,3,"N.MP4",2*MB,avisar=False); c.grabando=False
    m.espera("Copiado N.MP4"); m.espera("Todo al día"); m.parar(); bien(d,D+"ZR/Vídeo/V.MOV","V.MOV",160*MB); return c
@prueba
def corte_a_mitad(d,ip):
    c=Camara(ip,lento=.06); c.poner(1,1,"V.MOV",200*MB); m=Motor(d,c); m.espera("Conectada"); time.sleep(1.5); c.apagar(); m.espera("Desconectada"); time.sleep(4); c.encender()
    m.espera("Sigo con V.MOV",seg=40); m.espera("Todo al día"); m.parar(); bien(d,D+"ZR/Vídeo/V.MOV","V.MOV",200*MB); assert c.leidos<=208*MB,c.leidos/MB; return c
@prueba
def se_va_la_luz_en_el_pc(d,ip):
    c=Camara(ip,lento=.05); c.poner(1,1,"V.MOV",300*MB); c.poner(1,2,"F.JPG",MB); m=Motor(d,c); m.espera("Copiado F.JPG"); time.sleep(2.5); m.p.kill(); m.p.wait()
    c.poner(1,3,"CON_PC_APAGADO.JPG",MB); time.sleep(.5); antes=c.leidos; m=Motor(d,c); m.espera("Todo al día"); m.parar()
    assert "Sigo con V.MOV" in m.t and "Copiado F.JPG" not in m.t and "Copiado CON_PC_APAGADO" in m.t; bien(d,D+"ZR/Vídeo/V.MOV","V.MOV",300*MB); assert c.leidos-antes<240*MB; assert len(archivos(d))==3; return c
@prueba
def solo_lo_nuevo(d,ip):
    c=Camara(ip)
    for i in range(1500): c.poner(1,i+1,"DSC_%04d.NEF"%i,MB,avisar=False)
    m=Motor(d,c,extra=()); m.espera("lo que ya tiene (1500)"); m.escribir("n\n"); m.espera("Todo al día. Esperando"); c.poner(1,5000,"NUEVA.JPG",MB); m.espera("Copiado NUEVA"); m.parar()
    m=Motor(d,c); m.espera("Todo al día. Esperando"); m.parar(); assert archivos(d)==[D+"ZR/Fotos/NUEVA.JPG"]; return c
@prueba
def dos_camaras_iguales(d,ip):
    a=Camara(ip,serie="1",lento=.03); b=Camara(ip+"0",serie="2",lento=.03); a.poner(1,1,"DSC_1.MOV",60*MB); b.poner(1,1,"DSC_1.MOV",60*MB); b.poner(1,2,"B.JPG",MB)
    m=Motor(d,a,b); m.espera("Todo al día:",2); m.parar(); l=archivos(d); assert len(l)==3 and {x.split("/")[1] for x in l}=={"ZR","ZR 2"},l
    for x in l: bien(d,x,x.split("/")[-1],os.path.getsize(d+"/fotos/"+x))
    assert a.despedidas==b.despedidas==1 and not b.errores; return a
@prueba
def tarjeta_estropeada(d,ip):
    c=Camara(ip); c.tarjeta_mala=1; c.poner(1,1,"F.NEF",9*MB); c.poner(2,2,"F.NEF",9*MB); c.poner(1,3,"PERDIDA.NEF",MB)
    m=Motor(d,c); m.espera("Copiado F.NEF",seg=60); m.espera("no deja leer PERDIDA",seg=60); time.sleep(4); m.parar(); bien(d,D+"ZR/Fotos/F.NEF","F.NEF",9*MB); assert m.t.count("PERDIDA")==1
    c.tarjeta_mala=None; m=Motor(d,c); m.espera("Copiado PERDIDA"); m.parar(); return c
@prueba
def cambio_de_tarjeta(d,ip):
    c=Camara(ip); c.poner(1,1,"A.JPG",MB); m=Motor(d,c); m.espera("Copiado A.JPG"); c.arch.clear(); c.avisar(0x4005); time.sleep(.3); c.poner(1,1,"B.JPG",MB,avisar=False); c.avisar(0x4004)
    m.espera("Copiado B.JPG"); m.parar(); bien(d,D+"ZR/Fotos/B.JPG","B.JPG",MB); return c
@prueba
def mas_de_4_gb(d,ip):
    c=Camara(ip); z=4*2**30+77*MB+5; c.poner(1,1,"G.MOV",z); m=Motor(d,c); m.espera("Todo al día",seg=170); m.parar(); bien(d,D+"ZR/Vídeo/G.MOV","G.MOV",z); return c
@prueba
def rechazada_y_z5(d,ip):
    """Una que no deja leer ni sabe enviar: se le pregunta una vez y se la deja en paz."""
    c=Camara(ip,guids=set()); z=Camara(ip+"0",modelo="Z 5"); z.ordenes=[o for o in Z5 if o!=0x9010]; z.niega=True; z.poner(1,7,"DSC_1.JPG",MB); m=Motor(d,c,z); m.espera("no acepta este PC"); m.espera("[Z5] No he conseguido leer su tarjeta por Wi-Fi"); time.sleep(6); m.parar()
    assert m.t.count("no acepta")==1 and 0x1016 not in z.log and z.log.count(0x101B)==2 and z.log.count(0x1001)==1 and z.despedidas==1 and not z.errores,z.log
    inf=open(d+"/datos/informe_motor.txt").read(); assert "contenido 0x200F" in inf; return c
def z5_que_envia(ip):
    z=Camara(ip,modelo="Z 5",serie="55"); z.ordenes=Z5; z.niega=True; z.poner(1,1,"VIEJA.NEF",MB); return z
@prueba
def z5_envia(d,ip):
    """Lo marcado antes, lo que se hace después, un rato de silencio, y nada más que eso."""
    z=z5_que_envia(ip); z.enviar(7,"DSC_1.NEF",27*MB+5); z.enviar(8,"DSC_2.JPG",MB); z.pregunta_en_espera=True; t=time.time(); m=Motor(d,z); m.espera("Todo al día: 2"); assert time.time()-t<8; assert z.enviadas==[7,8]
    time.sleep(24); assert "sigo aquí" in z.log and z.sesiones==1 and "Desconectada" not in m.t
    z.enviar(9,"DSC_3.MOV",40*MB); m.espera("Copiado DSC_3.MOV"); m.espera("Todo al día: 1")
    # mismo archivo otra vez: se recibe, pero no se duplica
    z.cola.append(8); m.espera("DSC_2.JPG ya estaba"); time.sleep(.5); assert z.enviadas==[7,8,9,8]
    m.parar(); bien(d,D+"Z5/Fotos/DSC_1.NEF","DSC_1.NEF",27*MB+5); bien(d,D+"Z5/Vídeo/DSC_3.MOV","DSC_3.MOV",40*MB); assert len(archivos(d))==3 and 0x1016 not in z.log and 0x9435 not in z.log,archivos(d)
    assert z.colgada and "apaga y enciende su Wi-Fi" in open(d+"/datos/informe_motor.txt").read(); return z
@prueba
def z5_salir_mientras_envia(d,ip):
    """Al salir se acaba la foto, no se pide otra y se despide: la cámara no se queda colgada."""
    z=z5_que_envia(ip); z.lento=.5; z.enviar(7,"DSC_1.NEF",28*MB); z.enviar(8,"DSC_2.NEF",28*MB); m=Motor(d,z); time.sleep(4); m.parar()
    assert not z.colgada and z.despedidas==1 and archivos(d)==[D+"Z5/Fotos/DSC_1.NEF"] and z.enviadas==[] and z.cola==[8],(z.colgada,z.despedidas,archivos(d),z.cola); bien(d,D+"Z5/Fotos/DSC_1.NEF","DSC_1.NEF",28*MB)
    # como no se le confirmó, la vuelve a enviar: no se duplica
    z.cola=[7,8]; z.libres=set(); z.lento=0; m=Motor(d,z); m.espera("DSC_1.NEF ya estaba"); m.espera("Copiado DSC_2.NEF"); m.parar(); assert len(archivos(d))==2; return z
@prueba
def z5_corte_enviando(d,ip):
    """Se apaga a media foto: no se confirma, y al volver sigue por donde iba."""
    z=z5_que_envia(ip); z.lento=.2; z.enviar(7,"DSC_1.MOV",200*MB); m=Motor(d,z); time.sleep(6); z.apagar(); m.espera("Desconectada"); assert z.enviadas==[] and not [a for a in archivos(d) if ".a_medias" not in a],(z.enviadas,archivos(d))
    z.cola=[7]; z.libres=set(); z.lento=0; time.sleep(1); z.encender(); m.espera("Sigo con DSC_1.MOV",seg=40); m.espera("Copiado DSC_1.MOV"); m.espera("Todo al día"); assert z.enviadas==[7]; m.parar(); bien(d,D+"Z5/Vídeo/DSC_1.MOV","DSC_1.MOV",200*MB); assert z.leidos<=212*MB,z.leidos/MB; return z
@prueba
def z5_interrumpe_el_envio(d,ip):
    """Al hacer una foto, la Z5 corta el envío y no se recupera hasta volver a conectar: que no se espere de más."""
    z=z5_que_envia(ip); z.interrumpe=2; z.enviar(7,"DSC_1.NEF",28*MB+3); t=time.time(); m=Motor(d,z); m.espera("Copiado DSC_1.NEF",seg=40); t=time.time()-t; assert t<16 and z.sesiones==3,(t,z.sesiones)
    m.espera("Todo al día"); m.parar(); assert z.enviadas==[7] and "Sigo con DSC_1.NEF" in m.t and z.leidos<=29*MB; z.libres=set(); bien(d,D+"Z5/Fotos/DSC_1.NEF","DSC_1.NEF",28*MB+3); return z
@prueba
def z5_se_apaga_esperando(d,ip):
    z=z5_que_envia(ip); m=Motor(d,z); m.espera("recibo las fotos"); time.sleep(1); z.apagar(); m.espera("Desconectada"); z.encender(); z.enviar(7,"DSC_1.JPG",MB); m.espera("Copiado DSC_1.JPG",seg=40); m.parar(); return z
@prueba
def z5_que_si_deja(d,ip):
    z=Camara(ip,modelo="Z 5",serie="55"); z.ordenes=Z5; z.poner(1,7,"DSC_1.JPG",MB); m=Motor(d,z); m.espera("Copiado DSC_1.JPG"); m.parar(); assert archivos(d)==[D+"Z5/Fotos/DSC_1.JPG"]; return z
@prueba
def reflex_por_cable(d,ip):
    """Una réflex antigua: sin tarjetas de Nikon, sin tamaño real y sin leer a trozos."""
    c=Camara(ip,modelo="NIKON D700",serie="7"); c.ordenes=[0x1001,0x1002,0x1003,0x1004,0x1007,0x1008,0x1009,0x1015]; c.poner(1,1,"DSC_1.NEF",12*MB); c.poner(1,2,"DSC_2.JPG",3*MB)
    m=Motor(d,extra=("--todo","--usb-simulado",ip+":15740")); m.espera("Conectada por cable"); m.espera("Todo al día: 2"); c.poner(1,3,"DSC_3.JPG",MB); m.espera("Copiado DSC_3.JPG")
    c.cortar(); m.espera("Desconectada"); m.espera("Conectada por cable",2,seg=40); m.espera("Todo al día. Esp"); m.parar(); assert len(archivos(d))==3; bien(d,D+"D700/Fotos/DSC_1.NEF","DSC_1.NEF",12*MB); return c
@prueba
def cable_y_wifi_a_la_vez(d,ip):
    """Copiando por Wi-Fi se enchufa el cable: sigue por el cable y no repite nada."""
    w=Camara(ip,serie="1234567",lento=.9); u=Camara(ip+"0",modelo="NIKON DSC ZR",serie="0001234567"); u.ordenes=NORMAL; u.apagar()
    for c in (w,u): c.poner(1,1,"F.JPG",MB); c.poner(1,2,"V.MOV",200*MB)
    m=Motor(d,w,extra=("--todo","--usb-simulado",ip+"0:15740")); m.espera("Copiado F.JPG"); time.sleep(3); u.encender(); m.espera("dejo el Wi-Fi",seg=60); m.espera("Conectada por cable"); m.espera("Todo al día")
    n=w.sesiones; time.sleep(14); m.parar(); assert w.sesiones<=n+1 and "Sigo con V.MOV" in m.t and m.t.count("Copiado F.JPG")==1 and archivos(d)==[D+"ZR/Fotos/F.JPG",D+"ZR/Vídeo/V.MOV"],(w.sesiones,n,archivos(d))
    bien(d,D+"ZR/Vídeo/V.MOV","V.MOV",200*MB); assert not u.errores and w.leidos+u.leidos<=210*MB; return w
@prueba
def cable_grabando(d,ip):
    c=Camara(ip,modelo="NIKON DSC ZR",serie="3"); c.ordenes=NORMAL; c.niega_modo=True; c.poner(1,1,"A.JPG",MB); m=Motor(d,extra=("--todo","--usb-simulado",ip+":15740")); m.espera("Todo al día: 1"); c.grabando=True; m.espera("Grabando"); c.poner(1,2,"B.JPG",MB); time.sleep(2); assert "Copiado B" not in m.t
    c.grabando=False; m.espera("Copiado B.JPG"); m.parar(); assert c.log.count(0x9435)==1; return c
@prueba
def z5_por_cable(d,ip):
    c=Camara(ip,modelo="Z 5",serie="55"); c.ordenes=[o for o in Z5 if o!=0x9010]; c.poner(1,1,"A.NEF",40*MB+7); m=Motor(d,extra=("--todo","--usb-simulado",ip+":15740")); m.espera("Copiado A.NEF"); c.grabando=True; m.espera("Grabando"); c.grabando=False; m.espera("terminada"); m.parar()
    bien(d,D+"Z5/Fotos/A.NEF","A.NEF",40*MB+7); assert c.log.count(0x1016)==1; inf=open(d+"/datos/informe_motor.txt").read(); assert "Modo aplicación: respuesta 0x2001" in inf and "Estado de grabación: 0x400" in inf; return c
@prueba
def r3d_pedido_a_mano(d,ip):
    """Solo se copia el que se ha pedido, sigue tras un corte y no se vuelve a copiar."""
    os.makedirs(d+"/datos"); json.dump({"camaras":{"ZR#9":"ZR"},"pedidos":{"ZR#9":[["A.R3D","20261226T213000"]]}},open(d+"/datos/ajustes.json","w"))
    c=Camara(ip,serie="9",lento=.05); z=4*2**30+9*MB if False else 180*MB; c.poner(1,1,"A.R3D",z); c.poner(2,101,"A.R3D",z,"20261226T213001"); c.poner(1,2,"A.MP4",MB); c.poner(1,3,"B.R3D",50*MB)
    m=Motor(d,c); m.espera("Copiado A.MP4"); time.sleep(1.2); c.cortar(); m.espera("Sigo con A.R3D"); m.espera("Todo al día"); assert json.load(open(d+"/datos/ajustes.json"))["pedidos"]=={"ZR#9":[]}
    c.cortar(); m.espera("Todo al día. Esp"); m.parar(); assert archivos(d)==[D+"ZR/Vídeo/A.MP4",D+"ZR/Vídeo/A.R3D"],archivos(d); bien(d,D+"ZR/Vídeo/A.R3D","A.R3D",z); return c
@prueba
def borrados_del_pc(d,ip):
    c=Camara(ip); c.poner(1,1,"A.JPG",MB); c.poner(1,2,"B.JPG",MB); m=Motor(d,c); m.espera("Todo al día: 2"); os.remove(d+"/fotos/"+D+"ZR/Fotos/A.JPG"); c.cortar(); m.espera("1 archivos ya copiados no están"); m.parar(); assert len(archivos(d))==1; return c
@prueba
def ya_estaba_grabando(d,ip):
    c=Camara(ip); c.poner(1,1,"A.JPG",MB); c.grabando=True; m=Motor(d,c); m.espera("quizá grabando"); c.grabando=False; m.espera("Copiado A.JPG",seg=30); m.parar(); return c
@prueba
def conecta_mientras_graba(d,ip):
    """Visto en la ZR real: acepta la conexión, pero no el modo aplicación."""
    c=Camara(ip); c.abre_grabando=True; c.grabando=True; c.poner(1,1,"VIEJA.JPG",MB); m=Motor(d,c,extra=()); m.espera("Espero a que termines"); time.sleep(3)
    assert "primera vez" not in m.t and c.leidos==0; c.grabando=False; c.poner(1,2,"N.R3D",10**9); c.poner(1,3,"N.MP4",2*MB); m.espera("lo que ya tiene (2)"); m.escribir("s\n"); m.espera("Todo al día: 2")
    c.grabando=True; m.espera("Grabando"); c.grabando=False; m.espera("terminada")   # ya puede volver a grabar
    c.cortar(); m.espera("Conectada",2); m.espera("Todo al día. Esp"); m.parar(); assert m.t.count("N.R3D se queda")==1; return c
@prueba
def dos_motores(d,ip):
    c=Camara(ip); m=Motor(d,c); m.espera("Conectada"); r=subprocess.run([EXE,"--datos",d+"/datos","--carpeta",d+"/fotos"],capture_output=True,text=True); assert r.returncode==2 and "otra ventana" in r.stderr; m.parar(); return c
@prueba
def se_anuncia_en_la_red(d,ip):
    q=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); q.connect(("192.0.2.9",9)); yo=q.getsockname()[0]; c=Camara(yo); c.poner(1,1,"A.JPG",MB)
    s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); s.bind(("",5353)); s.setsockopt(socket.IPPROTO_IP,socket.IP_ADD_MEMBERSHIP,socket.inet_aton("224.0.0.251")+socket.inet_aton(yo))
    def nom(x): return b"".join(bytes([len(p)])+p.encode() for p in x)+b"\0"
    txt=b"\x09apps=$DSC"; r=struct.pack(">6H",0,0x8400,0,1,0,0)+nom(["NIKON_ZR_1","_ptp","_tcp","local"])+struct.pack(">HHIH",16,0x8001,120,len(txt))+txt
    def f():
        while True: _,o=s.recvfrom(9000); s.sendto(r,o)
    threading.Thread(target=f,daemon=True).start(); m=Motor(d); m.espera("Copiado A.JPG"); m.parar(); c.apagar(); return c
class Rara(Camara):
    """Tras una foto se porta mal durante un rato: ocupada, callada, o solo pregunta si seguimos ahí."""
    modo=None; hasta=0; solo=PARTES
    def __init__(s,*a,**k): s.op={}; Camara.__init__(s,*a,**k)
    def rx(s,c):
        t,d=Camara.rx(s,c)
        if t==6: s.op[c]=struct.unpack("<IH",d[:6])[1]
        return t,d
    def tx(s,c,t,d=b""):
        if time.time()<s.hasta and s.op.get(c) in s.solo:
            if s.modo=="ocupada":
                if t in (9,10,12): return
                if t==7: d=struct.pack("<H",0x2019)+d[2:]
            if s.modo=="pregunta" and t==9:
                try:
                    while time.time()<s.hasta: Camara.tx(s,c,0x0D); time.sleep(1); 
                except OSError: pass
        Camara.tx(s,c,t,d)
    def mal(s,modo,dura,solo=PARTES): s.modo,s.solo,s.hasta=modo,solo,time.time()+dura
def foto_durante_video(d,c,m,modo,dura,solo=PARTES):
    c.poner(1,1,"V.MOV",200*MB); m=Motor(d,c); m.espera("Conectada"); time.sleep(2); c.mal(modo,dura,solo); c.poner(1,2,"F.NEF",5*MB); c.poner(2,2002,"F.NEF",5*MB)
    m.espera("Todo al día",seg=60); m.parar(); bien(d,D+"ZR/Vídeo/V.MOV","V.MOV",200*MB); bien(d,D+"ZR/Fotos/F.NEF","F.NEF",5*MB); assert "no deja leer" not in m.t; return m
@prueba
def ocupada_al_hacer_la_foto(d,ip):
    c=Rara(ip,lento=.08); m=foto_durante_video(d,c,None,"ocupada",4); assert "Sigo con V.MOV" in m.t; return c
@prueba
def ocupada_del_todo(d,ip):
    c=Rara(ip,lento=.08); foto_durante_video(d,c,None,"ocupada",4,PARTES|{0x1007,0x1008,0x9209,0x9421,0x1015}); return c
@prueba
def solo_pregunta_si_seguimos(d,ip):
    c=Rara(ip,lento=.08); m=foto_durante_video(d,c,None,"pregunta",26); assert "no contesta a la última orden" in m.t; return c
@prueba
def ocupada_mucho_rato_no_se_rinde(d,ip):
    c=Rara(ip); c.mal("ocupada",40); c.poner(1,1,"F.NEF",MB); m=Motor(d,c); m.espera("no deja leer F.NEF",seg=30); m.espera("Copiado F.NEF",seg=90); m.parar(); return c
def cambiar_byte(d,ruta,donde):
    with open(f"{d}/fotos/{ruta}","r+b") as f: f.seek(donde); b=f.read(1); f.seek(donde); f.write(bytes([b[0]^1]))
@prueba
def comprobar_tarjeta(d,ip):
    """Encuentra un solo bit cambiado a media copia, lo que falta en el PC y lo que mide otra cosa. No toca nada."""
    c=Camara(ip); c.poner(1,1,"A.NEF",9*MB+5); c.poner(2,101,"A.NEF",9*MB+5,"20261226T213001"); c.poner(1,2,"V.MOV",41*MB+1); c.poner(1,3,"B.JPG",MB); c.poner(1,4,"X.R3D",50*MB); c.poner(1,5,"X.MP4",2*MB); c.poner(1,6,"CORTA.JPG",MB); c.poner(1,7,"BORRADA.JPG",MB)
    m=Motor(d,c); m.espera("Todo al día: 6"); m.parar(); antes=c.leidos
    cambiar_byte(d,D+"ZR/Vídeo/V.MOV",23*MB+7); os.truncate(d+"/fotos/"+D+"ZR/Fotos/CORTA.JPG",MB-1); os.remove(d+"/fotos/"+D+"ZR/Fotos/BORRADA.JPG"); l=archivos(d); h={x:hashlib.sha256(open(d+"/fotos/"+x,"rb").read()).digest() for x in l}
    m=Motor(d,c,extra=("--comprobar",)); m.espera("Tarjeta comprobada"); assert "Tarjeta comprobada: 3 iguales, 2 distintos, 0 sin poder leer, 2 que no están en el PC." in m.t,m.t
    assert "V.MOV no es igual" in m.t and "CORTA.JPG no es igual" in m.t; m.parar(); assert c.leidos-antes<=(9+24+4+1+2+1)*MB,(c.leidos-antes)/MB
    assert archivos(d)==l and all(hashlib.sha256(open(d+"/fotos/"+x,"rb").read()).digest()==h[x] for x in l); assert "BORRADA.JPG está en la tarjeta y no en el PC" in open(d+"/datos/informe_motor.txt").read(); return c
@prueba
def comprobar_con_cortes(d,ip):
    """Lo nuevo se copia antes, y si se va la cámara sigue sin repetir lo ya comprobado."""
    c=Camara(ip); [c.poner(1,i,f"V{i}.MOV",60*MB,avisar=False) for i in range(1,5)]; m=Motor(d,c); m.espera("Todo al día: 4"); m.parar(); antes=c.leidos; c.lento=.06
    m=Motor(d,c,extra=("--comprobar",)); m.espera("Compruebo"); time.sleep(1.5); t=time.time(); c.poner(1,9,"NUEVA.NEF",5*MB); m.espera("Copiado NUEVA.NEF"); assert time.time()-t<2 and "comprobada" not in m.t
    time.sleep(.5); c.grabando=True; m.espera("Grabando"); n=c.leidos; time.sleep(2); assert c.leidos==n; c.errores.clear(); c.grabando=False; m.espera("terminada"); time.sleep(.5); assert "comprobada" not in m.t; c.cortar(); m.espera("Conectada",2,seg=40); m.espera("Tarjeta comprobada: 5 iguales, 0 distintos, 0 sin poder leer, 0 que",seg=40); m.parar(); assert c.leidos-antes<=(240+5+5+64)*MB,(c.leidos-antes)/MB; return c
@prueba
def comprobar_tarjeta_que_falla(d,ip):
    """Si una tarjeta no deja leer, vale la otra; y si solo estaba en esa, se dice."""
    c=Camara(ip); c.poner(1,1,"A.NEF",5*MB); c.poner(2,101,"A.NEF",5*MB,"20261226T213001"); c.poner(1,2,"B.NEF",5*MB,"20261226T214000"); m=Motor(d,c); m.espera("Todo al día: 2"); m.parar(); c.tarjeta_mala=1
    m=Motor(d,c,extra=("--comprobar",)); m.espera("Tarjeta comprobada: 1 iguales, 0 distintos, 1 sin poder leer, 0 que",seg=24); assert "B.NEF no se ha podido comprobar" in m.t; m.parar(); return c
@prueba
def comprobar_por_cable(d,ip):
    """Réflex que solo da archivos enteros, y la Z5."""
    c=Camara(ip,modelo="NIKON D700",serie="7"); c.ordenes=[0x1001,0x1002,0x1003,0x1004,0x1007,0x1008,0x1009,0x1015]; c.poner(1,1,"DSC_1.NEF",12*MB); c.poner(1,2,"DSC_2.JPG",3*MB); e=("--todo","--usb-simulado",ip+":15740")
    m=Motor(d,extra=e); m.espera("Todo al día: 2"); m.parar(); cambiar_byte(d,D+"D700/Fotos/DSC_2.JPG",3*MB-1); m=Motor(d,extra=e+("--comprobar",)); m.espera("Tarjeta comprobada: 1 iguales, 1 distintos, 0"); m.parar(); assert not c.errores; c.apagar()
    z=Camara(ip+"0",modelo="Z 5",serie="55"); z.ordenes=[o for o in Z5 if o!=0x9010]; z.poner(1,1,"A.NEF",40*MB+7); e=("--todo","--usb-simulado",ip+"0:15740")
    m=Motor(d,extra=e); m.espera("Copiado A.NEF"); m.parar(); m=Motor(d,extra=e+("--comprobar",)); m.espera("Tarjeta comprobada: 1 iguales, 0 distintos, 0"); m.parar(); return z
def nokia(d):
    """Las carpetas de un Nokia 6500c de verdad."""
    r=d+"/nokia"; f={}
    for c in ("Photos","Videos","Music","Themes","Graphics/Wallpapers","Tones/Ringtones","Recordings","Filereceived"): os.makedirs(f"{r}/{c}")
    def pon(ruta,b,cuando): open(f"{r}/{ruta}","wb").write(b); t=time.mktime(time.strptime(cuando,"%Y-%m-%d %H:%M")); os.utime(f"{r}/{ruta}",(t,t)); f[ruta]=b
    pon("Photos/15072008.jpg",b"\xff\xd8"+os.urandom(600_000),"2008-07-15 18:30"); pon("Photos/15072008(001).jpg",b"\xff\xd8"+os.urandom(400_000),"2008-07-15 18:31"); pon("Videos/VID.3gp",b"\0\0\0\x18ftyp3gp4"+os.urandom(9*MB),"2008-12-01 09:00")
    pon("Graphics/Wallpapers/fondo.jpg",b"\xff\xd8"+os.urandom(9),"2007-01-01 00:00"); pon("Music/c.mp3",b"x"*99,"2007-01-01 00:00"); pon("Photos/nota.txt",b"x"*99,"2007-01-01 00:00")
    return r,f,pon
def huella(r): return {os.path.join(p,x):(os.stat(os.path.join(p,x)).st_mtime_ns,hashlib.sha256(open(os.path.join(p,x),"rb").read()).digest()) for p,_,l in os.walk(r) for x in l}
@prueba
def nokia_como_unidad(d,ip):
    """Copia solo fotos y vídeos, los ordena por su día, no repite, y no cambia nada en el móvil."""
    r,f,pon=nokia(d); h=huella(r); e=("--todo","--unidad","Nokia 6500c="+r); m=Motor(d,extra=e); m.espera("Todo al día: 3"); m.parar(); assert "Conectada por cable." in m.t,m.t
    l=sorted(archivos(d)); assert l==["2008-07-15/Nokia 6500c/Fotos/15072008.jpg","2008-07-15/Nokia 6500c/Fotos/15072008_001_.jpg","2008-12-01/Nokia 6500c/Vídeo/VID.3gp"],l
    assert open(d+"/fotos/"+l[2],"rb").read()==f["Videos/VID.3gp"]; assert huella(r)==h
    pon("Photos/16072008.jpg",b"\xff\xd8"+os.urandom(5000),"2008-07-16 10:00"); m=Motor(d,extra=e+("--comprobar",)); m.espera("Copiado 16072008.jpg"); m.espera("Tarjeta comprobada: 4 iguales, 0 distintos, 0 sin poder leer, 1 que"); m.parar(); assert m.t.count("Copiado ")==1 and len(archivos(d))==4
@prueba
def nokia_se_desenchufa(d,ip):
    """Al quitarlo se da cuenta, y al volver a ponerlo sigue con lo que haya nuevo."""
    r,f,pon=nokia(d); e=("--nuevo","--unidad","Nokia 6500c="+r); m=Motor(d,extra=e); m.espera("Todo al día"); assert archivos(d)==[] or not archivos(d); os.rename(r,r+"_"); m.espera("Desconectada",seg=10)
    os.rename(r+"_",r); pon("Photos/NUEVA.JPG",b"\xff\xd8"+os.urandom(5000),"2009-01-01 10:00"); m.espera("Copiado NUEVA.JPG",seg=45); m.parar(); assert list(archivos(d))==["2009-01-01/Nokia 6500c/Fotos/NUEVA.JPG"]
@prueba
def lumix_como_unidad(d,ip):
    """Una compacta de 2006: sus .MOV no empiezan como los de ahora."""
    r=d+"/lumix"; os.makedirs(r+"/DCIM/100_PANA"); os.makedirs(r+"/MISC"); a={"P1000001.JPG":b"\xff\xd8"+os.urandom(3*MB),"P1000002.MOV":b"\0\0\0\x08wide\0\1\2\3mdat"+os.urandom(5*MB)}
    for n,b in a.items(): open(f"{r}/DCIM/100_PANA/{n}","wb").write(b)
    open(r+"/MISC/AUTPRINT.MRK","wb").write(b"x"); m=Motor(d,extra=("--todo","--unidad","Lumix FX3="+r)); m.espera("Todo al día: 2"); m.parar(); l=archivos(d); assert len(l)==2 and all("/Lumix FX3/" in x for x in l),l; assert "OJO" not in m.t,m.t
@prueba
def ventana_congelada(d,ip):
    """Como un clic en la consola de Windows: deja de aceptar texto."""
    import fcntl
    c=Camara(ip,lento=.02); c.poner(1,1,"V.MOV",900*MB); r,w=os.pipe(); fcntl.fcntl(w,1031,4096)
    p=subprocess.Popen([EXE,"--carpeta",d+"/fotos","--datos",d+"/datos","--todo","--ip",ip],stdin=subprocess.DEVNULL,stdout=w); fin=time.time()+40
    f=lambda: open(d+"/datos/informe_motor.txt").read() if os.path.exists(d+"/datos/informe_motor.txt") else ""
    os.write(w,b"") ; time.sleep(3); c.poner(1,2,"F.NEF",5*MB)
    # llenar la tubería: nadie la lee
    while "Todo al día" not in f(): assert time.time()<fin,f(); time.sleep(.2)
    for i in range(60): c.poner(1,100+i,"L%03d_nombre_largo_para_llenar_la_ventana.JPG"%i,1000)
    while f().count("Copiado L")<60: assert time.time()<fin,f()[-500:]; time.sleep(.2)
    # Hasta 6 s si estaba esperando entre búsquedas, más 3 s que se le dan a la ventana congelada
    t=time.time(); p.send_signal(signal.SIGINT); p.wait(20); t=time.time()-t; assert t<11,f"tardó {t:.1f} s en cerrarse"; bien(d,D+"ZR/Vídeo/V.MOV","V.MOV",900*MB); return c
elegidas=[f for f in PRUEBAS if len(sys.argv)<2 or f.__name__ in sys.argv[1:]]; malas=[]
for i,f in enumerate(elegidas):
    d=tempfile.mkdtemp(prefix="motor_"); t=time.time()
    try:
        c=f(d,f"127.0.{i+1}.2"); assert not (c and c.errores),c.errores; assert not (os.path.isdir(d+"/fotos/.a_medias") and os.listdir(d+"/fotos/.a_medias")) or f.__name__=="x","quedan restos"
        print(f"OK   {f.__name__} ({time.time()-t:.1f} s)",flush=True)
    except Exception as e: malas.append(f.__name__); print(f"MAL  {f.__name__}: {type(e).__name__} línea {e.__traceback__.tb_next.tb_lineno if e.__traceback__.tb_next else '?'}: {str(e)[:1500]}",flush=True)
    subprocess.run(["pkill","-f",d]); shutil.rmtree(d,ignore_errors=True)
print("FALLAN:",malas); sys.exit(bool(malas))
