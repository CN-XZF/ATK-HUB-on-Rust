Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "x64.nsh"
!include "WinVer.nsh"

!define APP "ATK Hub Rust"
!define EXE "atk-hub-rs.exe"
!define VERSION "0.6.0"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ATKHubRust"

Name "${APP}"
OutFile "..\dist\ATK-Hub-Rust-${VERSION}-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\ATK Hub Rust"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileDescription" "ATK Hub Rust 安装程序"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "ATK Hub Rust contributors"

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  SetRegView 32
  SetShellVarContext current
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "ATK Hub Rust 需要 Windows 10 或更高版本。" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
FunctionEnd

Section "ATK Hub Rust"
  SetOutPath "$INSTDIR"
  ClearErrors
  ${If} ${IsNativeAMD64}
    File /oname=${EXE} "..\target\x86_64-pc-windows-gnu\release\${EXE}"
  ${Else}
    File /oname=${EXE} "..\target\x86-build\i686-pc-windows-gnu\release\${EXE}"
  ${EndIf}
  IfErrors failed
  File /oname=SourceSans3-LICENSE.txt "..\assets\source-sans-license.txt"
  File /oname=NotoSansSC-OFL.txt "..\assets\noto-sans-sc-OFL.txt"
  IfErrors failed
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors failed
  CreateShortCut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${KEY}" "UninstallString" "$\"$INSTDIR\Uninstall.exe$\""
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  IfErrors failed done
failed:
  MessageBox MB_OK|MB_ICONSTOP "安装已中止。如果 ATK Hub Rust 正在运行，请关闭后重试。" /SD IDOK
  SetErrorLevel 1
  Abort
done:
SectionEnd

Function un.onInit
  SetRegView 32
  SetShellVarContext current
FunctionEnd

Section "Uninstall"
  ClearErrors
  Delete "$INSTDIR\${EXE}"
  IfErrors busy
  Delete "$INSTDIR\SourceSans3-LICENSE.txt"
  Delete "$INSTDIR\NotoSansSC-OFL.txt"
  Delete "$SMPROGRAMS\${APP}.lnk"
  DeleteRegKey HKCU "${KEY}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Goto done
busy:
  MessageBox MB_OK|MB_ICONSTOP "请关闭 ATK Hub Rust，然后重新卸载。" /SD IDOK
  SetErrorLevel 1
  Abort
done:
SectionEnd
