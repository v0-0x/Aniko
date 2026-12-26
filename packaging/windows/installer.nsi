; Sabiko's installer: for the user who runs it, without an administrator.
; build.ps1 gives VERSION, PARTS (the version as four numbers), FILES (the
; folder with what's installed) and OUT (the installer to write).
Unicode true
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinVer.nsh
!include x64.nsh

!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\Sabiko"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"
!define APPROVED "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"

!define VIDEO "Software\Classes\Sabiko.Video"

; The kinds of files Sabiko is offered for under "Open with".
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
  WriteRegStr HKCU "Software\Classes\${KIND}\OpenWithProgids" "Sabiko.Video" ""
!macroend
!macro TakeBack KIND
  DeleteRegValue HKCU "Software\Classes\${KIND}\OpenWithProgids" "Sabiko.Video"
!macroend

Name "Sabiko"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Sabiko"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
SetCompressor /SOLID lzma
ManifestDPIAware true
BrandingText "Sabiko ${VERSION}"

VIProductVersion "${PARTS}"
VIAddVersionKey "ProductName" "Sabiko"
VIAddVersionKey "FileDescription" "Sabiko Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-or-later"

!define MUI_ICON "sabiko.ico"
!define MUI_UNICON "sabiko.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Sabiko.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Waits until Sabiko has ended: its files can't be written while it runs.
!macro WaitForSabiko UN
Function ${UN}WaitForSabiko
  again:
  IfFileExists "$INSTDIR\Sabiko.exe" 0 done
  ClearErrors
  FileOpen $0 "$INSTDIR\Sabiko.exe" a
  IfErrors 0 closed
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Sabiko is running. Quit it first: with a right click on its icon in the taskbar's corner, or by closing its window." /SD IDCANCEL IDRETRY again
  SetErrorLevel 2
  Quit
  closed:
  FileClose $0
  done:
FunctionEnd
!macroend
!insertmacro WaitForSabiko ""
!insertmacro WaitForSabiko "un."

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Sabiko needs a 64-bit Windows 10 or 11." /SD IDOK
    SetErrorLevel 3
    Quit
  ${EndIf}
FunctionEnd

Section
  Call WaitForSabiko
  SetOutPath "$INSTDIR"
  File /r "${FILES}\*.*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Sabiko.lnk" "$INSTDIR\Sabiko.exe"
  ; An update leaves it away if the user did.
  ReadRegStr $0 HKCU "${UNINSTALL}" "DisplayVersion"
  ${If} $0 == ""
    CreateShortcut "$DESKTOP\Sabiko.lnk" "$INSTDIR\Sabiko.exe"
  ${EndIf}

  WriteRegStr HKCU "${VIDEO}" "" "Video"
  WriteRegStr HKCU "${VIDEO}\DefaultIcon" "" "$INSTDIR\Sabiko.exe,0"
  WriteRegStr HKCU "${VIDEO}\shell\open\command" "" '"$INSTDIR\Sabiko.exe" "%1"'
  !insertmacro EachKind Offer
  ; Explorer keeps pictures of icons: it has to look at them again.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Sabiko"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\Sabiko.exe"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Sabiko"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0

  ; Started at login: from where it is now.
  ReadRegStr $0 HKCU "${RUN}" "Sabiko"
  ${If} $0 != ""
    WriteRegStr HKCU "${RUN}" "Sabiko" '"$INSTDIR\Sabiko.exe" --background'
  ${EndIf}
SectionEnd

; The library, settings and history stay, in %APPDATA%\Sabiko.
Section "Uninstall"
  Call un.WaitForSabiko
  Delete "$INSTDIR\Sabiko.exe"
  Delete "$INSTDIR\*.dll"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir /r "$INSTDIR\licenses"
  RMDir /r "$INSTDIR\update.new"
  RMDir /r "$INSTDIR\update.old"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Sabiko.lnk"
  Delete "$DESKTOP\Sabiko.lnk"
  DeleteRegValue HKCU "${RUN}" "Sabiko"
  DeleteRegValue HKCU "${APPROVED}" "Sabiko"
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\Sabiko"
  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegKey HKCU "${VIDEO}"
  !insertmacro EachKind TakeBack
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
