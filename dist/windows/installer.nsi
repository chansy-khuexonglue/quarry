Unicode true
!include "MUI2.nsh"
Name "Quarry"
OutFile "/src/dist/Quarry-0.1.0-windows-x64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Quarry"
RequestExecutionLevel user
!define MUI_ICON "/src/assets/icon/quarry.ico"
!define MUI_UNICON "/src/assets/icon/quarry.ico"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
Section "Install"
  SetOutPath "$INSTDIR"
  File "/src/dist/windows/Quarry/Quarry.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateDirectory "$SMPROGRAMS\Quarry"
  CreateShortcut "$SMPROGRAMS\Quarry\Quarry.lnk" "$INSTDIR\Quarry.exe"
  CreateShortcut "$DESKTOP\Quarry.lnk" "$INSTDIR\Quarry.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Quarry" "DisplayName" "Quarry"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Quarry" "DisplayVersion" "0.1.0"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Quarry" "DisplayIcon" "$INSTDIR\Quarry.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Quarry" "UninstallString" "$INSTDIR\Uninstall.exe"
SectionEnd
Section "Uninstall"
  Delete "$INSTDIR\Quarry.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Quarry\Quarry.lnk"
  RMDir "$SMPROGRAMS\Quarry"
  Delete "$DESKTOP\Quarry.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Quarry"
SectionEnd
