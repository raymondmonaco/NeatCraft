!include "MUI2.nsh"
SetCompressor zlib

!ifndef BIN_PATH
  !define BIN_PATH "${__FILEDIR__}\..\..\target\release\neatcraft.exe"
!endif

; The build scripts pass the version from Cargo.toml
!ifndef VERSION
  !error "Pass the version: makensis /DVERSION=x.y.z neatcraft.nsi"
!endif

Name "NeatCraft"
OutFile "${__FILEDIR__}\..\..\dist\windows\NeatCraft-${VERSION}-Windows-x64-Setup.exe"
InstallDir "$PROGRAMFILES64\NeatCraft"
InstallDirRegKey HKLM "Software\NeatCraft" "InstallDir"
RequestExecutionLevel admin

!define MUI_ICON "${__FILEDIR__}\..\..\assets\icon.ico"
!define MUI_UNICON "${__FILEDIR__}\..\..\assets\icon.ico"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\neatcraft.exe"
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Section "NeatCraft" SecMain
  SetOutPath "$INSTDIR"
  File "${BIN_PATH}"
  File "${__FILEDIR__}\..\..\assets\icon.ico"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\NeatCraft"
  CreateShortcut "$SMPROGRAMS\NeatCraft\NeatCraft.lnk" "$INSTDIR\neatcraft.exe" "" "$INSTDIR\icon.ico" 0
  CreateShortcut "$SMPROGRAMS\NeatCraft\Uninstall NeatCraft.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortcut "$DESKTOP\NeatCraft.lnk" "$INSTDIR\neatcraft.exe" "" "$INSTDIR\icon.ico" 0

  WriteRegStr HKLM "Software\NeatCraft" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\NeatCraft" "DisplayName" "NeatCraft"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\NeatCraft" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\NeatCraft" "Publisher" "NeatCraft"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\NeatCraft" "DisplayIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\NeatCraft" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd

Section "Uninstall"
  Delete "$DESKTOP\NeatCraft.lnk"
  RMDir /r "$SMPROGRAMS\NeatCraft"
  Delete "$INSTDIR\neatcraft.exe"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\NeatCraft"
  DeleteRegKey HKLM "Software\NeatCraft"
SectionEnd
