; Aniko's installer: for the user who runs it, without an administrator.
; build.ps1 gives VERSION, PARTS (the version as four numbers), FILES (the
; folder with what's installed) and OUT (the installer to write).
Unicode true
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinVer.nsh
!include x64.nsh

!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\Aniko"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"
!define APPROVED "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"

!define VIDEO "Software\Classes\Aniko.Video"

; The Aniko of before 3.0.70, which ran in Electron, in Windows' list of
; programs. Its updater starts this with "--updated /S --force-run".
!define ELECTRON "29140502-c316-5a62-bc96-9626fcdd8b27"
!define ELECTRON_UNINSTALLER "Uninstall Aniko.exe"

; The kinds of files Aniko is offered for under "Open with".
!macro EachKind DO
  !insertmacro ${DO} ".mkv"
  !insertmacro ${DO} ".mp4"
  !insertmacro ${DO} ".m4v"
  !insertmacro ${DO} ".webm"
  !insertmacro ${DO} ".avi"
  !insertmacro ${DO} ".mov"
  !insertmacro ${DO} ".mpg"
  !insertmacro ${DO} ".mpeg"
  !insertmacro ${DO} ".ts"
  !insertmacro ${DO} ".m2ts"
  !insertmacro ${DO} ".ogv"
  !insertmacro ${DO} ".flv"
  !insertmacro ${DO} ".wmv"
!macroend
!macro Offer KIND
  WriteRegStr HKCU "Software\Classes\${KIND}\OpenWithProgids" "Aniko.Video" ""
!macroend
!macro TakeBack KIND
  DeleteRegValue HKCU "Software\Classes\${KIND}\OpenWithProgids" "Aniko.Video"
!macroend

Name "Aniko"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Aniko"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
SetCompressor /SOLID lzma
ManifestDPIAware true
BrandingText "Aniko ${VERSION}"

VIProductVersion "${PARTS}"
VIAddVersionKey "ProductName" "Aniko"
VIAddVersionKey "FileDescription" "Aniko Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-or-later"

!define MUI_ICON "aniko.ico"
!define MUI_UNICON "aniko.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Aniko.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Waits until Aniko has ended: its files can't be written while it runs. An
; update comes while it still ends.
!macro WaitForAniko UN
Function ${UN}WaitForAniko
  StrCpy $1 0
  again:
  IfFileExists "$INSTDIR\Aniko.exe" 0 done
  ClearErrors
  FileOpen $0 "$INSTDIR\Aniko.exe" a
  IfErrors 0 closed
  IntOp $1 $1 + 1
  Sleep 500
  IntCmp $1 20 0 again
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Aniko is running. Quit it first: with a right click on its icon in the taskbar's corner, or by closing its window." /SD IDCANCEL IDRETRY again
  SetErrorLevel 2
  Quit
  closed:
  FileClose $0
  done:
FunctionEnd
!macroend
!insertmacro WaitForAniko ""
!insertmacro WaitForAniko "un."

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Aniko needs a 64-bit Windows 10 or 11." /SD IDOK
    SetErrorLevel 3
    Quit
  ${EndIf}
  ; In the other one's place, unless it's told where.
  ReadRegStr $0 HKCU "Software\${ELECTRON}" "InstallLocation"
  ${If} $0 != ""
  ${AndIf} $INSTDIR == "$LOCALAPPDATA\Programs\Aniko"
    StrCpy $INSTDIR $0
  ${EndIf}
FunctionEnd

; Its data stays, and is copied when Aniko first starts.
Function RemoveElectron
  ReadRegStr $0 HKCU "Software\${ELECTRON}" "InstallLocation"
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$0\${ELECTRON_UNINSTALLER}"
    InitPluginsDir
    CopyFiles /SILENT "$0\${ELECTRON_UNINSTALLER}" "$PLUGINSDIR\electron.exe"
    ExecWait '"$PLUGINSDIR\electron.exe" /S /currentuser --updated _?=$0'
    Delete "$0\${ELECTRON_UNINSTALLER}"
  ${EndIf}
FunctionEnd

Section
  Call WaitForAniko
  Call RemoveElectron
  SetOutPath "$INSTDIR"
  File /r "${FILES}\*.*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Aniko.lnk" "$INSTDIR\Aniko.exe"
  ; An update leaves it away if the user did.
  ReadRegStr $0 HKCU "${UNINSTALL}" "DisplayVersion"
  ${If} $0 == ""
    CreateShortcut "$DESKTOP\Aniko.lnk" "$INSTDIR\Aniko.exe"
  ${EndIf}

  WriteRegStr HKCU "${VIDEO}" "" "Video"
  WriteRegStr HKCU "${VIDEO}\DefaultIcon" "" "$INSTDIR\Aniko.exe,0"
  WriteRegStr HKCU "${VIDEO}\shell\open\command" "" '"$INSTDIR\Aniko.exe" "%1"'
  !insertmacro EachKind Offer
  ; Explorer keeps pictures of icons: it has to look at them again.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Aniko"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\Aniko.exe"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Aniko"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0

  ; Started at login: from where it is now.
  ReadRegStr $0 HKCU "${RUN}" "Aniko"
  ${If} $0 != ""
    WriteRegStr HKCU "${RUN}" "Aniko" '"$INSTDIR\Aniko.exe" --background'
  ${EndIf}

  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "--force-run" $1
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\Aniko.exe"'
  ${EndIf}
SectionEnd

; The library, settings and history stay, in %APPDATA%\Sabiko.
Section "Uninstall"
  Call un.WaitForAniko
  Delete "$INSTDIR\Aniko.exe"
  Delete "$INSTDIR\*.dll"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir /r "$INSTDIR\licenses"
  RMDir /r "$INSTDIR\update.new"
  RMDir /r "$INSTDIR\update.old"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Aniko.lnk"
  Delete "$DESKTOP\Aniko.lnk"
  DeleteRegValue HKCU "${RUN}" "Aniko"
  DeleteRegValue HKCU "${APPROVED}" "Aniko"
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\Aniko"
  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegKey HKCU "${VIDEO}"
  !insertmacro EachKind TakeBack
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
