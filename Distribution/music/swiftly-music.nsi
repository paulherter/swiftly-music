; Swiftly Music Setup (NSIS). Per-user install, no admin rights. Built by Werkzeuge/package-music.sh with
; makensis -DVERSION=x.y.z -DSTAGE=<folder with "Swiftly Music.exe"> -DOUTFILE=<Setup.exe> -DICON=<ico>
Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "nsDialogs.nsh"
!include "FileFunc.nsh"
!insertmacro un.GetParameters
!insertmacro un.GetOptions
Name "Swiftly Music"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Swiftly Music"
InstallDirRegKey HKCU "Software\Swiftly Music" "Dir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Swiftly Music.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
; The usual choice of an uninstaller: keep the user's data (default) or remove it too. Off by default; a silent uninstall
; ("/S") keeps the data unless "/PURGE" is given as well.
UninstPage custom un.PurgePage un.PurgeLeave
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "English"
LangString PurgeText ${LANG_GERMAN} "Deine Anmeldungen, Einstellungen und Downloads bleiben sonst auf diesem PC."
LangString PurgeText ${LANG_ENGLISH} "Otherwise your sign-ins, settings and downloads stay on this PC."
LangString PurgeBox ${LANG_GERMAN} "Auch Anmeldungen, Einstellungen und Downloads entfernen"
LangString PurgeBox ${LANG_ENGLISH} "Also remove sign-ins, settings and downloads"
LangString RunningText ${LANG_GERMAN} "Swiftly Music läuft noch. Beende die App und versuch es noch mal."
LangString RunningText ${LANG_ENGLISH} "Swiftly Music is still running. Quit the app and try again."
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Swiftly Music"
VIAddVersionKey "FileDescription" "Swiftly Music Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
; The build tells the installers of two betas apart (Werkzeuge/release-files.py reads it).
VIAddVersionKey "Comments" "Swiftly Music ${VERSION} (${BUILD})"
VIAddVersionKey "CompanyName" "Paul Herter"

; Windows locks the exe of a running app: writing to it fails. Without this the setup stops in the middle with a list of file
; names. A silent run ends with error level 5 and changes nothing.
!macro WaitUntilClosed UN
Function ${UN}WaitUntilClosed
  again:
  IfFileExists "$INSTDIR\Swiftly Music.exe" 0 free
  ClearErrors
  FileOpen $9 "$INSTDIR\Swiftly Music.exe" a
  IfErrors 0 close
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(RunningText)" /SD IDCANCEL IDRETRY again
  SetErrorLevel 5
  Quit
  close:
  FileClose $9
  free:
FunctionEnd
!macroend
!insertmacro WaitUntilClosed ""
!insertmacro WaitUntilClosed "un."

Section "Install"
  Call WaitUntilClosed
  SetOutPath "$INSTDIR"
  File "${STAGE}\Swiftly Music.exe"
  File "${STAGE}\README.txt"
  File /r "${STAGE}\LICENSES"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Swiftly Music.lnk" "$INSTDIR\Swiftly Music.exe"
  WriteRegStr HKCU "Software\Swiftly Music" "Dir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Swiftly Music" "DisplayName" "Swiftly Music"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Swiftly Music" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Swiftly Music" "Publisher" "Paul Herter"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Swiftly Music" "DisplayIcon" "$INSTDIR\Swiftly Music.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Swiftly Music" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd

Var PurgeCheck
Var Purge

Function un.onInit
  StrCpy $Purge 0
  ${un.GetParameters} $0
  ${un.GetOptions} $0 "/PURGE" $1
  ${IfNot} ${Errors}
    StrCpy $Purge 1
  ${EndIf}
FunctionEnd

Function un.PurgePage
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 24u "$(PurgeText)"
  Pop $0
  ${NSD_CreateCheckbox} 0 30u 100% 12u "$(PurgeBox)"
  Pop $PurgeCheck
  ${If} $Purge == 1
    ${NSD_Check} $PurgeCheck
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function un.PurgeLeave
  ${NSD_GetState} $PurgeCheck $Purge
FunctionEnd

Section "Uninstall"
  Call un.WaitUntilClosed
  Delete "$INSTDIR\Swiftly Music.exe"
  Delete "$INSTDIR\README.txt"
  RMDir /r "$INSTDIR\LICENSES"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Swiftly Music.lnk"
  DeleteRegKey HKCU "Software\Swiftly Music"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Swiftly Music"
  ; The person's data only on request: everything the app keeps lies in this one folder (sign-ins, settings, songs, pictures).
  ${If} $Purge == 1
    RMDir /r "$APPDATA\Swiftly Music"
  ${EndIf}
SectionEnd
