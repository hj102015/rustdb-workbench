; RustDB Workbench Windows installer (NSIS).
; APP_DIR / VERSION / OUT_FILE are passed in by scripts/package-windows.ps1.
; Keep this file ASCII-only: makensis reads a BOM-less source as ANSI, so UTF-8
; literals would end up garbled in installed shortcuts.
!ifndef APP_DIR
!error "APP_DIR is required"
!endif
!ifndef VERSION
!error "VERSION is required"
!endif
!ifndef OUT_FILE
!error "OUT_FILE is required"
!endif

!define PRODUCT_NAME "RustDB Workbench"
!define PRODUCT_ID "RustDBWorkbench"
!define PRODUCT_PUBLISHER "RustDB Workbench contributors"
!define PRODUCT_WEBSITE "https://github.com/hj102015/rustdb-workbench"

; APP_DIR may arrive with either separator; NSIS resolves File against the native
; Windows separator, so normalize a forward-slash path to backslashes.
!searchreplace APP_DIR_NATIVE "${APP_DIR}" "/" "\"

Unicode true
SetCompressor /SOLID lzma
Name "${PRODUCT_NAME}"
OutFile "${OUT_FILE}"
InstallDir "$PROGRAMFILES64\${PRODUCT_NAME}"
InstallDirRegKey HKLM "Software\${PRODUCT_ID}" "InstallDir"
RequestExecutionLevel admin

!include "MUI2.nsh"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Section "RustDB Workbench" SEC_MAIN
    SetShellVarContext all
    SetRegView 64
    SetOutPath "$INSTDIR"
    File "/oname=rustdb-workbench.exe" "${APP_DIR_NATIVE}\rustdb-workbench.exe"
    File "${APP_DIR_NATIVE}\jdbc-bridge.jar"
    File "/nonfatal" "${APP_DIR_NATIVE}\JdbcBridge.java"
    File "/nonfatal" "${APP_DIR_NATIVE}\README.md"
    File "/nonfatal" "${APP_DIR_NATIVE}\LICENSE"

    WriteUninstaller "$INSTDIR\Uninstall.exe"
    WriteRegStr HKLM "Software\${PRODUCT_ID}" "InstallDir" "$INSTDIR"

    WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_ID}" "DisplayName" "${PRODUCT_NAME}"
    WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_ID}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_ID}" "Publisher" "${PRODUCT_PUBLISHER}"
    WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_ID}" "URLInfoAbout" "${PRODUCT_WEBSITE}"
    WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_ID}" "DisplayIcon" "$INSTDIR\rustdb-workbench.exe"
    WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_ID}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_ID}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_ID}" "NoModify" 1
    WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_ID}" "NoRepair" 1
    SectionGetSize ${SEC_MAIN} $0
    WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_ID}" "EstimatedSize" $0

    CreateDirectory "$SMPROGRAMS\${PRODUCT_NAME}"
    CreateShortcut "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk" "$INSTDIR\rustdb-workbench.exe"
    CreateShortcut "$SMPROGRAMS\${PRODUCT_NAME}\Uninstall ${PRODUCT_NAME}.lnk" "$INSTDIR\Uninstall.exe"
SectionEnd

Section "Uninstall"
    SetShellVarContext all
    SetRegView 64
    Delete "$INSTDIR\rustdb-workbench.exe"
    Delete "$INSTDIR\jdbc-bridge.jar"
    Delete "$INSTDIR\JdbcBridge.java"
    Delete "$INSTDIR\README.md"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\Uninstall.exe"
    Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
    Delete "$SMPROGRAMS\${PRODUCT_NAME}\Uninstall ${PRODUCT_NAME}.lnk"
    RMDir "$SMPROGRAMS\${PRODUCT_NAME}"
    RMDir "$INSTDIR"
    DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_ID}"
    DeleteRegKey HKLM "Software\${PRODUCT_ID}"
SectionEnd
