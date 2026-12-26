Unicode True
RequestExecutionLevel user
ManifestDPIAware true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"

!define PRODUCT "墨页 · Inkdown Native"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Inkdown.Native"
!define CLASS "Inkdown.Native.Markdown"
Name "${PRODUCT}"
Caption "${PRODUCT} ${VERSION}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Inkdown Native"
Icon "${ICON}"
UninstallIcon "${ICON}"
SetCompressor /SOLID lzma
SetCompressorDictSize 32
ShowInstDetails show
ShowUninstDetails show
VIProductVersion "1.0.0.1"
VIAddVersionKey "FileDescription" "${PRODUCT}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 machaoxin0407"
Var Portable
!define MUI_ABORTWARNING
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEPAGE_TITLE "安装墨页原生版"
!define MUI_WELCOMEPAGE_TEXT "这是独立的候选版本，使用 Rust 和 GPUI 原生渲染。安装过程无需联网。$\r$\n$\r$\n墨页 0.5 和原有笔记库将保留。迁移操作需要在原生版中单独发起。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\inkdown-native.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  SetShellVarContext current
  SetRegView 64
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "请使用 64 位 Windows。"
    Abort
  ${EndIf}
  StrCpy $Portable "0"
  IfSilent 0 +2
    StrCpy $Portable "1"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/INTEGRATE" $R1
  ${IfNot} ${Errors}
    StrCpy $Portable "0"
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/PORTABLE" $R1
  ${IfNot} ${Errors}
    StrCpy $Portable "1"
  ${EndIf}
FunctionEnd

Section "墨页原生版（必需）" SecMain
  SectionIn RO
  SetShellVarContext current
  SetRegView 64
  ; NSIS wildcard checks also match "." and ".." inside an empty folder.
  IfFileExists "$INSTDIR\.inkdown-native" check_marker
  IfFileExists "$INSTDIR\*.*" enumerate install
  enumerate:
    ClearErrors
    FindFirst $0 $1 "$INSTDIR\*.*"
    IfErrors occupied
  check_entry:
    StrCmp $1 "" empty
    StrCmp $1 "." advance
    StrCmp $1 ".." advance
    FindClose $0
    Goto occupied
  advance:
    FindNext $0 $1
    IfErrors empty check_entry
  empty:
    FindClose $0
    Goto install
  check_marker:
    ClearErrors
    FileOpen $0 "$INSTDIR\.inkdown-native" r
    IfErrors occupied
    FileRead $0 $1
    FileClose $0
    StrCmpS $1 "Inkdown Native ${VERSION}" install occupied
  occupied:
    MessageBox MB_OK|MB_ICONSTOP "这个目录已经有其他文件。请选择空文件夹，旧版与笔记库均不应作为安装位置。" /SD IDOK
    SetErrorLevel 3
    Abort
  install:
  SetOutPath "$INSTDIR"
  File "${PAYLOAD}\inkdown-native.exe"
  File "${PAYLOAD}\inkdown-typeset.exe"
  File "${PAYLOAD}\README.md"
  File "${PAYLOAD}\LICENSE"
  File "${PAYLOAD}\THIRD_PARTY_NOTICES.txt"
  File "${PAYLOAD}\.inkdown-native"
  ${If} $Portable == "0"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    CreateShortcut "$SMPROGRAMS\墨页原生版.lnk" "$INSTDIR\inkdown-native.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\inkdown-native.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "machaoxin0407"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${EndIf}
SectionEnd

Section /o "添加桌面快捷方式" SecDesktop
  ${If} $Portable == "0"
    CreateShortcut "$DESKTOP\墨页原生版.lnk" "$INSTDIR\inkdown-native.exe"
  ${EndIf}
SectionEnd

Section "加入 Markdown 的「打开方式」菜单" SecOpen
  ${If} $Portable == "0"
    WriteRegStr HKCU "Software\Classes\${CLASS}" "" "Markdown 文档"
    WriteRegStr HKCU "Software\Classes\${CLASS}" "FriendlyTypeName" "Markdown 文档"
    WriteRegStr HKCU "Software\Classes\${CLASS}\DefaultIcon" "" '"$INSTDIR\inkdown-native.exe",0'
    WriteRegStr HKCU "Software\Classes\${CLASS}\shell\open\command" "" '"$INSTDIR\inkdown-native.exe" "%1"'
    WriteRegStr HKCU "Software\Classes\Applications\inkdown-native.exe" "FriendlyAppName" "${PRODUCT}"
    WriteRegStr HKCU "Software\Classes\Applications\inkdown-native.exe\shell\open\command" "" '"$INSTDIR\inkdown-native.exe" "%1"'
    !macro associate ext
      WriteRegStr HKCU "Software\Classes\.${ext}\OpenWithProgids" "${CLASS}" ""
      WriteRegStr HKCU "Software\Classes\Applications\inkdown-native.exe\SupportedTypes" ".${ext}" ""
    !macroend
    !insertmacro associate md
    !insertmacro associate markdown
    !insertmacro associate mdown
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ${EndIf}
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "安装本机应用、离线排版程序和使用说明。不会读取、迁移或删除个人笔记。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "在当前用户的桌面上添加「墨页原生版」。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecOpen} "在 .md、.markdown、.mdown 的打开方式中添加墨页原生版。保留现有默认程序。"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  SetRegView 64
  SetShellVarContext current
  ClearErrors
  FileOpen $0 "$INSTDIR\.inkdown-native" r
  IfErrors skip_uninstall
  FileRead $0 $1
  FileClose $0
  StrCmpS $1 "Inkdown Native ${VERSION}" remove_package
  skip_uninstall:
    SetErrorLevel 3
    Abort
  remove_package:
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $0 == $INSTDIR
    Delete "$DESKTOP\墨页原生版.lnk"
    Delete "$SMPROGRAMS\墨页原生版.lnk"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    DeleteRegKey HKCU "Software\Classes\${CLASS}"
    DeleteRegKey HKCU "Software\Classes\Applications\inkdown-native.exe"
    DeleteRegValue HKCU "Software\Classes\.md\OpenWithProgids" "${CLASS}"
    DeleteRegValue HKCU "Software\Classes\.mdown\OpenWithProgids" "${CLASS}"
    DeleteRegValue HKCU "Software\Classes\.markdown\OpenWithProgids" "${CLASS}"
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ${EndIf}
  Delete "$INSTDIR\inkdown-native.exe"
  Delete "$INSTDIR\inkdown-typeset.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.txt"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\.inkdown-native"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
