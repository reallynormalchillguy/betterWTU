; Instalador de betterWTU. Solo para el usuario actual, sin permisos de administrador.
; Compilar desde la carpeta del proyecto:
;   makensis -INPUTCHARSET UTF8 -DVERSION=0.6.0 -DEXE=ruta/betterWTU.exe -DSALIDA=betterWTU-setup.exe -NOCD instalador/betterWTU.nsi
Unicode true
RequestExecutionLevel user
; Sin comprimir: ocupa poco y el antivirus puede ver lo que lleva dentro
SetCompress off
ManifestDPIAware true
!include MUI2.nsh
!include nsDialogs.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinMessages.nsh
!include x64.nsh

!define CLAVE "Software\Microsoft\Windows\CurrentVersion\Uninstall\betterWTU"
!define ARRANQUE "Software\Microsoft\Windows\CurrentVersion\Run"
Name "betterWTU"
OutFile "${SALIDA}"
InstallDir "$LOCALAPPDATA\Programs\betterWTU"
BrandingText "betterWTU ${VERSION}"
VIProductVersion "${VERSION}.0"
VIFileVersion "${VERSION}.0"
!macro DATOS idioma
  VIAddVersionKey /LANG=${idioma} ProductName "betterWTU"
  VIAddVersionKey /LANG=${idioma} FileDescription "betterWTU setup"
  VIAddVersionKey /LANG=${idioma} FileVersion "${VERSION}"
  VIAddVersionKey /LANG=${idioma} ProductVersion "${VERSION}"
  VIAddVersionKey /LANG=${idioma} LegalCopyright "Unofficial. Not affiliated with Nikon."
!macroend

!define MUI_ICON "recursos\icono.ico"
!define MUI_UNICON "recursos\icono.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "instalador\lateral.bmp"
Page custom PaginaInicio PaginaInicioFin
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "$(LISTO)"
!define MUI_FINISHPAGE_TEXT "$(LISTO_TEXTO)"
!define MUI_FINISHPAGE_RUN "$INSTDIR\betterWTU.exe"
!define MUI_FINISHPAGE_RUN_TEXT "$(ABRIR)"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro DATOS ${LANG_ENGLISH}
!insertmacro DATOS ${LANG_SPANISH}

LangString TITULO ${LANG_SPANISH} "Instalar betterWTU ${VERSION}"
LangString TITULO ${LANG_ENGLISH} "Install betterWTU ${VERSION}"
LangString ACTUALIZAR ${LANG_SPANISH} "Actualizar a betterWTU ${VERSION}"
LangString ACTUALIZAR ${LANG_ENGLISH} "Update to betterWTU ${VERSION}"
LangString SUBTITULO ${LANG_SPANISH} "Copia al PC las fotos y vídeos de tu cámara Nikon"
LangString SUBTITULO ${LANG_ENGLISH} "Copies photos and videos from your Nikon camera to this PC"
LangString EXPLICA ${LANG_SPANISH} "Se instala solo para ti, sin permisos de administrador. Tus fotos, tus ajustes y las cámaras emparejadas se quedan como están."
LangString EXPLICA ${LANG_ENGLISH} "It installs just for you, without administrator rights. Your photos, settings and paired cameras stay as they are."
LangString CON_WINDOWS ${LANG_SPANISH} "Abrir betterWTU al iniciar Windows"
LangString CON_WINDOWS ${LANG_ENGLISH} "Open betterWTU when Windows starts"
LangString ESTA_ABIERTA ${LANG_SPANISH} "betterWTU está abierta y la cerraré para seguir. Si tienes una Z5, Z6, Z7 o Z50 conectada por Wi-Fi, apágala antes."
LangString ESTA_ABIERTA ${LANG_ENGLISH} "betterWTU is open and I will close it to continue. If a Z5, Z6, Z7 or Z50 is connected over Wi-Fi, turn it off first."
LangString INSTALAR ${LANG_SPANISH} "Instalar"
LangString INSTALAR ${LANG_ENGLISH} "Install"
LangString LISTO ${LANG_SPANISH} "betterWTU está instalada"
LangString LISTO ${LANG_ENGLISH} "betterWTU is installed"
LangString LISTO_TEXTO ${LANG_SPANISH} "La tienes en el menú Inicio. Cuando está abierta, su icono sale junto al reloj."
LangString LISTO_TEXTO ${LANG_ENGLISH} "You'll find it in the Start menu. While it is open, its icon is next to the clock."
LangString ABRIR ${LANG_SPANISH} "Abrir betterWTU"
LangString ABRIR ${LANG_ENGLISH} "Open betterWTU"
LangString CERRANDO ${LANG_SPANISH} "Cerrando betterWTU..."
LangString CERRANDO ${LANG_ENGLISH} "Closing betterWTU..."
LangString NO_CIERRA ${LANG_SPANISH} "betterWTU no termina de cerrarse. Ciérrala desde su icono, junto al reloj, y vuelve a intentarlo."
LangString NO_CIERRA ${LANG_ENGLISH} "betterWTU is not closing. Close it from its icon next to the clock and try again."
LangString NO_64 ${LANG_SPANISH} "betterWTU necesita un Windows de 64 bits."
LangString NO_64 ${LANG_ENGLISH} "betterWTU needs 64-bit Windows."
LangString BORRAR_DATOS ${LANG_SPANISH} "¿Borrar también los ajustes, las cámaras emparejadas y la lista de lo ya copiado?$\n$\nTus fotos y vídeos no se tocan."
LangString BORRAR_DATOS ${LANG_ENGLISH} "Also delete the settings, paired cameras and the list of copied files?$\n$\nYour photos and videos are not touched."

Var Casilla
Var ConWindows
Var Abrir

; La cierra con educación, para que se despida de las cámaras, y espera a que acabe del todo.
!macro CERRAR
  FindWindow $0 "betterWTU_bandeja"
  ${If} $0 <> 0
    DetailPrint "$(CERRANDO)"
    System::Call 'user32::GetWindowThreadProcessId(p r0, *i .r1)'
    System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i r1) p .r2'
    SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=5000
    System::Call 'kernel32::WaitForSingleObject(p r2, i 25000) i .r3'
    System::Call 'kernel32::CloseHandle(p r2)'
    ${If} $2 P= 0
    ${OrIf} $3 <> 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "$(NO_CIERRA)" /SD IDOK
      SetErrorLevel 4
      Quit
    ${EndIf}
  ${EndIf}
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(NO_64)" /SD IDOK
    Abort
  ${EndIf}
  ; Lo pone la propia app al actualizarse: que la vuelva a abrir
  StrCpy $Abrir 0
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/ABRIR" $1
  ${IfNot} ${Errors}
    StrCpy $Abrir 1
  ${EndIf}
  ; Si ya se abría con Windows, desde donde fuera, que siga igual
  StrCpy $ConWindows 0
  ReadRegStr $0 HKCU "${ARRANQUE}" "betterWTU"
  ${If} $0 != ""
    StrCpy $ConWindows 1
  ${EndIf}
FunctionEnd

Function Volver
  ${If} $Abrir = 1
  ${AndIf} ${FileExists} "$INSTDIR\betterWTU.exe"
    Exec '"$INSTDIR\betterWTU.exe"'
  ${EndIf}
FunctionEnd
Function .onInstSuccess
  Call Volver
FunctionEnd
Function .onInstFailed
  Call Volver
FunctionEnd

Function PaginaInicio
  ${If} ${FileExists} "$INSTDIR\betterWTU.exe"
    !insertmacro MUI_HEADER_TEXT "$(ACTUALIZAR)" "$(SUBTITULO)"
  ${Else}
    !insertmacro MUI_HEADER_TEXT "$(TITULO)" "$(SUBTITULO)"
  ${EndIf}
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 6u 100% 28u "$(EXPLICA)"
  Pop $0
  ${NSD_CreateCheckbox} 0 44u 100% 12u "$(CON_WINDOWS)"
  Pop $Casilla
  ${If} $ConWindows = 1
    ${NSD_Check} $Casilla
  ${EndIf}
  FindWindow $0 "betterWTU_bandeja"
  ${If} $0 <> 0
    ${NSD_CreateLabel} 0 72u 100% 28u "$(ESTA_ABIERTA)"
    Pop $0
  ${EndIf}
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:$(INSTALAR)"
  nsDialogs::Show
FunctionEnd

Function PaginaInicioFin
  ${NSD_GetState} $Casilla $ConWindows
FunctionEnd

Section
  !insertmacro CERRAR
  SetOutPath "$INSTDIR"
  File "/oname=betterWTU.exe" "${EXE}"
  WriteUninstaller "$INSTDIR\desinstalar.exe"
  CreateShortcut "$SMPROGRAMS\betterWTU.lnk" "$INSTDIR\betterWTU.exe"
  ${If} $ConWindows = 1
    WriteRegStr HKCU "${ARRANQUE}" "betterWTU" '"$INSTDIR\betterWTU.exe"'
  ${Else}
    DeleteRegValue HKCU "${ARRANQUE}" "betterWTU"
  ${EndIf}
  WriteRegStr HKCU "${CLAVE}" "DisplayName" "betterWTU"
  WriteRegStr HKCU "${CLAVE}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${CLAVE}" "DisplayIcon" "$INSTDIR\betterWTU.exe"
  WriteRegStr HKCU "${CLAVE}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${CLAVE}" "UninstallString" '"$INSTDIR\desinstalar.exe"'
  WriteRegStr HKCU "${CLAVE}" "QuietUninstallString" '"$INSTDIR\desinstalar.exe" /S'
  WriteRegDWORD HKCU "${CLAVE}" "EstimatedSize" 2000
  WriteRegDWORD HKCU "${CLAVE}" "NoModify" 1
  WriteRegDWORD HKCU "${CLAVE}" "NoRepair" 1
SectionEnd

Section Uninstall
  !insertmacro CERRAR
  ; Archivo a archivo: nunca se borra una carpeta con lo que tenga dentro
  Delete "$INSTDIR\betterWTU.exe"
  Delete "$INSTDIR\desinstalar.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\betterWTU.lnk"
  ReadRegStr $0 HKCU "${ARRANQUE}" "betterWTU"
  ${If} $0 == '"$INSTDIR\betterWTU.exe"'
    DeleteRegValue HKCU "${ARRANQUE}" "betterWTU"
  ${EndIf}
  DeleteRegKey HKCU "${CLAVE}"
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(BORRAR_DATOS)" /SD IDNO IDNO quedan
    Delete "$LOCALAPPDATA\betterWTU\ajustes.json"
    Delete "$LOCALAPPDATA\betterWTU\ajustes.tmp"
    Delete "$LOCALAPPDATA\betterWTU\copiados.jsonl"
    Delete "$LOCALAPPDATA\betterWTU\actualizacion.exe"
    Delete "$LOCALAPPDATA\betterWTU\informe.txt"
    Delete "$LOCALAPPDATA\betterWTU\informe_anterior.txt"
    RMDir "$LOCALAPPDATA\betterWTU"
  quedan:
SectionEnd
