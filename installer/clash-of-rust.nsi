Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"
!include "nsDialogs.nsh"
!include "WinMessages.nsh"

!ifdef NSIS_WIN32_MAKENSIS
  !define COMPILER_PATH_SEPARATOR "\"
!else
  !define COMPILER_PATH_SEPARATOR "/"
!endif
!searchreplace INSTALLER_LANGUAGES "${__FILEDIR__}/../translations/windows/nsis" "/" "${COMPILER_PATH_SEPARATOR}"
!searchreplace INSTALLER_ICON "${__FILEDIR__}/../resources/icons/app.ico" "/" "${COMPILER_PATH_SEPARATOR}"

!ifndef APP_VERSION
!define APP_VERSION "0.5.2-dev.1"
!endif
!ifndef APP_NUMERIC_VERSION
!define APP_NUMERIC_VERSION "0.5.2.0"
!endif
!ifndef APP_ARCH
!define APP_ARCH "x64"
!endif
!ifndef PAYLOAD
  !define PAYLOAD "../bundle"
!endif
!ifndef OUTPUT
  !define OUTPUT "../dist/Clash-of-Rust-${APP_VERSION}-windows-${APP_ARCH}-setup.exe"
!endif
!searchreplace OUTPUT_FILE "${OUTPUT}" "/" "${COMPILER_PATH_SEPARATOR}"
!searchreplace LICENSE_FILE "${PAYLOAD}/LICENSE" "/" "${COMPILER_PATH_SEPARATOR}"
  !define PRODUCT_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ClashOfRust"
  !define LEGACY_KEY "${PRODUCT_KEY}"
  !define APP_MUTEX "Local\ClashOfRust.Desktop"
  !define APP_EXIT_EVENT "Local\ClashOfRust.Exit"

  !define PRODUCT_HIVE HKLM
  RequestExecutionLevel admin

Name "Clash of Rust"
OutFile "${OUTPUT_FILE}"
InstallDir "$PROGRAMFILES64\Clash of Rust"
InstallDirRegKey ${PRODUCT_HIVE} "${PRODUCT_KEY}" "InstallLocation"
SetCompressor /SOLID lzma
!if "${APP_ARCH}" == "arm64"
  SetCompressorDictSize 64
!else
  SetCompressorDictSize 128
!endif
ShowInstDetails show
ShowUninstDetails show
VIProductVersion "${APP_NUMERIC_VERSION}"

!macro InstallerVersionInfo LANGUAGE DESCRIPTION
  VIAddVersionKey "/LANG=${LANGUAGE}" "ProductName" "Clash of Rust"
  VIAddVersionKey "/LANG=${LANGUAGE}" "FileDescription" "${DESCRIPTION}"
  VIAddVersionKey "/LANG=${LANGUAGE}" "FileVersion" "${APP_VERSION}"
  VIAddVersionKey "/LANG=${LANGUAGE}" "ProductVersion" "${APP_VERSION}"
  VIAddVersionKey "/LANG=${LANGUAGE}" "LegalCopyright" "Clash of Rust contributors · GPL-3.0-only"
!macroend

!define MUI_ABORTWARNING
!define MUI_ICON "${INSTALLER_ICON}"
!define MUI_UNICON "${INSTALLER_ICON}"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${LICENSE_FILE}"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
  !define MUI_FINISHPAGE_RUN
  !define MUI_FINISHPAGE_RUN_FUNCTION LaunchClient
  !define MUI_FINISHPAGE_RUN_TEXT "$(InstallerLaunch)"
  !define MUI_FINISHPAGE_SHOWREADME ""
  !define MUI_FINISHPAGE_SHOWREADME_TEXT "$(InstallerAddShortcuts)"
  !define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateShortcuts
  !define MUI_FINISHPAGE_NOREBOOTSUPPORT
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowCliPathOption
  !define MUI_PAGE_CUSTOMFUNCTION_LEAVE SaveCliPathOption
!insertmacro MUI_PAGE_FINISH
UninstPage custom un.DataOptions un.DataOptionsLeave
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
Var ExistingDir
Var ResultCode
Var LegacyInstall
Var KeepAutostart
Var UpdateMode
Var UpdateBackup
Var UpdateUiBackup
Var WaitDirectory
Var WaitPid
Var DeleteUserData
Var UserDataDir
Var DataOptionsDialog
Var DeleteDataCheckbox
Var InstallStage
Var InstallFile
Var InstallTarget
Var InstallWin32Error
Var InstallFailureCode
Var CliPathCheckbox
Var CliPathSelected

!include /CHARSET=UTF8 "${INSTALLER_LANGUAGES}${COMPILER_PATH_SEPARATOR}en.nsh"
!include /CHARSET=UTF8 "${INSTALLER_LANGUAGES}${COMPILER_PATH_SEPARATOR}zh-CN.nsh"

!macro Payload ACTION
  !insertmacro ${ACTION} "${PAYLOAD}/clash-of-rust.exe" "." "clash-of-rust.exe"
  !insertmacro ${ACTION} "${PAYLOAD}/clash-desktop-ui.exe" "." "clash-desktop-ui.exe"
  !insertmacro ${ACTION} "${PAYLOAD}/cor.exe" "." "cor.exe"
  !insertmacro ${ACTION} "${PAYLOAD}/clash-tun-launcher.exe" "." "clash-tun-launcher.exe"
  !insertmacro ${ACTION} "${PAYLOAD}/LICENSE" "." "LICENSE"
  !insertmacro ${ACTION} "${INSTALLER_ICON}" "resources" "clash-of-rust-${APP_VERSION}.ico"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/mihomo.exe" "resources" "mihomo.exe"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/GeoIP.dat" "resources" "GeoIP.dat"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/GeoSite.dat" "resources" "GeoSite.dat"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/Country.mmdb" "resources" "Country.mmdb"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/ASN.mmdb" "resources" "ASN.mmdb"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/geodata.json" "resources" "geodata.json"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/core.json" "resources" "core.json"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/default.yaml" "resources" "default.yaml"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/settings-defaults.json" "resources" "settings-defaults.json"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/THIRD-PARTY-NOTICES.txt" "resources" "THIRD-PARTY-NOTICES.txt"
  !insertmacro ${ACTION} "${__FILEDIR__}/../resources/fonts/LICENSE.txt" "resources" "SourceHanSans-LICENSE.txt"
  !insertmacro ${ACTION} "${__FILEDIR__}/../resources/fonts/LICENSE-NotoEmoji.txt" "resources" "NotoEmoji-LICENSE.txt"
  !insertmacro ${ACTION} "${__FILEDIR__}/../resources/countries/LICENSE-Unicode.txt" "resources" "Unicode-LICENSE.txt"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/ip-check/LICENSE" "resources/ip-check" "LICENSE"
  !insertmacro ${ACTION} "${PAYLOAD}/resources/ip-check/SOURCE.md" "resources/ip-check" "SOURCE.md"
!macroend

!macro PreflightFile SOURCE DIRECTORY NAME
  StrCpy $InstallFile "${DIRECTORY}/${NAME}"
  !searchreplace NATIVE_DIRECTORY "${DIRECTORY}" "/" "\"
  StrCpy $InstallTarget "$INSTDIR\${NATIVE_DIRECTORY}\${NAME}"
  ClearErrors
  CreateDirectory "$INSTDIR\${NATIVE_DIRECTORY}"
  !undef NATIVE_DIRECTORY
  ${If} ${Errors}
    StrCpy $InstallWin32Error 0
    Call FailInstallWrite
  ${EndIf}
  Call ProbeWritable
!macroend

!macro ExtractFile SOURCE DIRECTORY NAME
  StrCpy $InstallFile "${DIRECTORY}/${NAME}"
  StrCpy $InstallWin32Error 0
  ClearErrors
  !searchreplace NATIVE_DIRECTORY "${DIRECTORY}" "/" "\"
  SetOutPath "$INSTDIR\${NATIVE_DIRECTORY}"
  !undef NATIVE_DIRECTORY
  ${If} ${Errors}
    Call FailInstallWrite
  ${EndIf}
  !searchreplace SOURCE_FILE "${SOURCE}" "/" "${COMPILER_PATH_SEPARATOR}"
  File "/oname=${NAME}" "${SOURCE_FILE}"
  !undef SOURCE_FILE
  ${If} ${Errors}
    Call FailInstallWrite
  ${EndIf}
!macroend

Function SaveInstallFailure
  Push $0
  ClearErrors
  FileOpen $0 "$EXEDIR\installer-failure.json" w
  ${IfNot} ${Errors}
    FileWrite $0 '{"schema":1,"stage":"$InstallStage","file":"$InstallFile","win32_error":$InstallWin32Error,"exit_code":$InstallFailureCode}$\r$\n'
    FileClose $0
  ${EndIf}
  Pop $0
FunctionEnd

Function FailInstallWrite
  Call SaveInstallFailure
  Call RestoreUpdate
  SetErrorLevel $InstallFailureCode
  IfSilent write_failed_silent
    MessageBox MB_OK|MB_ICONSTOP "$(InstallerWriteFailed)"
  write_failed_silent:
  Abort
FunctionEnd

Function ProbeWritable
  Push $0
  Push $1
  Push $2
  Push $3
  StrCpy $2 0
  probe_write_retry:
    StrCpy $3 0
    System::Call 'kernel32::CreateFileW(w "$InstallTarget", i 0x40010000, i 7, p 0, i 3, i 0, p 0) p.r0 ?e'
    Pop $InstallWin32Error
    ${If} $0 == -1
    ${AndIf} $InstallWin32Error == 2
      System::Call 'kernel32::CreateFileW(w "$InstallTarget", i 0x40010000, i 7, p 0, i 1, i 0x100, p 0) p.r0 ?e'
      Pop $InstallWin32Error
      ${If} $0 != -1
        StrCpy $3 1
      ${EndIf}
    ${EndIf}
    ${If} $0 != -1
      System::Call 'kernel32::CloseHandle(p r0)'
      ${If} $3 == 1
        Delete "$InstallTarget"
      ${EndIf}
      Pop $3
      Pop $2
      Pop $1
      Pop $0
      Return
    ${EndIf}
    ${If} $InstallWin32Error == 32
    ${OrIf} $InstallWin32Error == 33
      ${If} $2 < 50
        IntOp $2 $2 + 1
        Sleep 100
        Goto probe_write_retry
      ${EndIf}
    ${EndIf}
    Pop $3
    Pop $2
    Pop $1
    Pop $0
    Call FailInstallWrite
FunctionEnd

Function LaunchClient
  ; Give the ordinary desktop process the foreground, not the elevated wizard.
  IfSilent launch_done
  ${If} $UpdateMode == 1
    Return
  ${EndIf}
  HideWindow
  ClearErrors
  ExecWait '"$INSTDIR\clash-of-rust.exe" --launch-after-install' $ResultCode
  ${If} ${Errors}
    StrCpy $ResultCode 1
  ${EndIf}
  ${If} $ResultCode != 0
    MessageBox MB_OK|MB_ICONINFORMATION "$(InstallerLaunchFromStart)"
  ${EndIf}
  launch_done:
FunctionEnd

Function ShowCliPathOption
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  ${NSD_SetState} $mui.FinishPage.Run ${BST_CHECKED}
  ${NSD_CreateCheckbox} 120u 130u 195u 14u "$(InstallerAddCliPath)"
  Pop $CliPathCheckbox
  SendMessage $mui.FinishPage.Run ${WM_GETFONT} 0 0 $0
  ${If} $0 != 0
    SendMessage $CliPathCheckbox ${WM_SETFONT} $0 1
  ${EndIf}
  SetCtlColors $CliPathCheckbox "" "${MUI_BGCOLOR}"
  ${NSD_SetState} $CliPathCheckbox $CliPathSelected

  ; Align all three finish-page checkboxes to one consistent left edge, height,
  ; and vertical step based on the actual DPI-scaled MUI2 checkbox geometry.
  System::Call 'user32::GetParent(p $mui.FinishPage.Run) p.r0'
  ${If} $0 != 0
    System::Call '*(i 0, i 0, i 0, i 0) p.r1'
    System::Call 'user32::GetWindowRect(p $mui.FinishPage.Run, p r1)'
    System::Call 'user32::MapWindowPoints(p 0, p r0, p r1, i 2)'
    System::Call '*$1(i .r2, i .r3, i .r4, i .r5)'
    IntOp $6 $4 - $2 ; width
    IntOp $7 $5 - $3 ; run height

    System::Call 'user32::GetWindowRect(p $mui.FinishPage.ShowReadme, p r1)'
    System::Call 'user32::MapWindowPoints(p 0, p r0, p r1, i 2)'
    System::Call '*$1(i .r8, i .r4, i .r9, i .r5)'
    IntOp $8 $5 - $4 ; readme height
    ${If} $8 > $7
      StrCpy $7 $8
    ${EndIf}

    System::Call 'user32::GetWindowRect(p $CliPathCheckbox, p r1)'
    System::Call 'user32::MapWindowPoints(p 0, p r0, p r1, i 2)'
    System::Call '*$1(i .r8, i .r9, i .r5, i .r5)'
    IntOp $9 $5 - $9 ; cli height
    ${If} $9 > $7
      StrCpy $7 $9
    ${EndIf}

    IntOp $8 $4 - $3 ; existing vertical step
    IntOp $9 $7 + 6
    ${If} $8 < $9
      StrCpy $8 $9
    ${EndIf}

    System::Call 'user32::SetWindowPos(p $mui.FinishPage.Run, p 0, i r2, i r3, i r6, i r7, i 0x14)'
    IntOp $4 $3 + $8
    System::Call 'user32::SetWindowPos(p $mui.FinishPage.ShowReadme, p 0, i r2, i r4, i r6, i r7, i 0x14)'
    IntOp $5 $4 + $8
    System::Call 'user32::SetWindowPos(p $CliPathCheckbox, p 0, i r2, i r5, i r6, i r7, i 0x14)'
    System::Free $1
  ${EndIf}
  Pop $9
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Function SaveCliPathOption
  ${NSD_GetState} $CliPathCheckbox $CliPathSelected
  Call ApplyCliPathOption
FunctionEnd

Function ApplyCliPathOption
  ${If} $CliPathSelected == ${BST_CHECKED}
    StrCpy $1 "--windows-cli-path-add"
  ${Else}
    StrCpy $1 "--windows-cli-path-remove"
  ${EndIf}
  ClearErrors
  StrCpy $ResultCode 1
  ExecWait '"$INSTDIR\clash-tun-launcher.exe" $1' $ResultCode
  ${IfNot} ${Errors}
  ${AndIf} $ResultCode == 0
    WriteRegDWORD ${PRODUCT_HIVE} "${PRODUCT_KEY}" "CliPathEnabled" $CliPathSelected
    Return
  ${EndIf}
  DetailPrint "$(InstallerCliPathFailed)"
  IfSilent path_done
  MessageBox MB_OK|MB_ICONEXCLAMATION "$(InstallerCliPathFailed)"
  path_done:
FunctionEnd

!macro CheckRunning PREFIX
  System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "${APP_MUTEX}") p.r0'
  ${If} $0 != 0
    System::Call 'kernel32::CloseHandle(p r0)'
    IfSilent ${PREFIX}silent ${PREFIX}interactive
    ${PREFIX}interactive:
      MessageBox MB_OK|MB_ICONEXCLAMATION "$(InstallerClientRunning)"
    ${PREFIX}silent:
      SetErrorLevel 3
      Abort
  ${EndIf}
!macroend

Function .onInit
!if "${APP_ARCH}" == "arm64"
  ${IfNot} ${IsNativeARM64}
    MessageBox MB_OK|MB_ICONSTOP "$(InstallerRequiresArm64)"
    SetErrorLevel 4
    Abort
  ${EndIf}
!else if "${APP_ARCH}" == "x64"
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(InstallerRequiresX64)"
    SetErrorLevel 4
    Abort
  ${EndIf}
!else
  !error "APP_ARCH must be x64 or arm64"
!endif
  SetRegView 64
    SetShellVarContext all
  StrCpy $LegacyInstall 0
  StrCpy $KeepAutostart 0
  StrCpy $UpdateMode 0
  StrCpy $UpdateBackup 0
  StrCpy $UpdateUiBackup 0
  ClearErrors
  ReadRegDWORD $CliPathSelected ${PRODUCT_HIVE} "${PRODUCT_KEY}" "CliPathEnabled"
  ${If} ${Errors}
    StrCpy $CliPathSelected ${BST_CHECKED}
  ${EndIf}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  StrCpy $WaitDirectory ""
  StrCpy $WaitPid ""
  ${GetOptions} $0 "/CORWAITDIR=" $WaitDirectory
  ${GetOptions} $0 "/CORWAITPID=" $WaitPid
  ClearErrors
  Call WaitForHandoff
  ReadRegStr $ExistingDir ${PRODUCT_HIVE} "${PRODUCT_KEY}" "InstallLocation"
    ${If} $ExistingDir == ""
      ReadRegStr $ExistingDir HKCU "${LEGACY_KEY}" "InstallLocation"
      ${If} $ExistingDir != ""
        StrCpy $LegacyInstall 1
      ${EndIf}
    ${EndIf}
  ${If} $ExistingDir != ""
    ${If} $LegacyInstall == 0
      StrCpy $INSTDIR $ExistingDir
    ${EndIf}
    ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "ClashOfRust"
    ${If} $0 == '"$ExistingDir\clash-of-rust.exe" --background'
      StrCpy $KeepAutostart 1
    ${EndIf}
    ReadRegStr $0 HKCU "Software\ClashOfRust\Autostart" "Executable"
    ${If} $0 == "$ExistingDir\clash-of-rust.exe"
      ; Query the task so an intentionally disabled task stays disabled.
      ExecWait '"$ExistingDir\clash-of-rust.exe" --autostart-status' $0
      ${If} $0 == 0
        StrCpy $KeepAutostart 1
      ${EndIf}
    ${EndIf}
    ; Clicking Update in the client authorizes this specific upgrade.
    ${If} $UpdateMode == 1
      Goto uninstall_existing
    ${EndIf}
    ; Ordinary silent reinstallation still requires explicit confirmation.
    IfSilent reinstall_silent reinstall_prompt
    reinstall_silent:
      SetErrorLevel 2
      Abort
    reinstall_prompt:
      MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(InstallerConfirmReplace)" IDYES uninstall_existing
      SetErrorLevel 2
      Abort
    uninstall_existing:
      ; Close the old version only once the user actually starts installation.
      Goto init_done
  ${EndIf}
  ${If} $UpdateMode == 1
    ; Never let an update silently turn into a new unrelated installation.
    SetErrorLevel 2
    Abort
  ${EndIf}
  !insertmacro CheckRunning init_
  init_done:
FunctionEnd

Function WaitForHandoff
  ${If} $WaitDirectory == ""
  ${AndIf} $WaitPid == ""
    Return
  ${EndIf}
  ${If} $UpdateMode != 1
  ${OrIf} $WaitDirectory == ""
  ${OrIf} $WaitPid < 2
    Goto handoff_failed
  ${EndIf}
  StrCpy $2 0
  handoff_wait:
    IfFileExists "$WaitDirectory\plan.json" 0 handoff_failed
    IfFileExists "$WaitDirectory\cancel" handoff_cancelled 0
    IfFileExists "$WaitDirectory\commit" 0 handoff_pending
    System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i $WaitPid) p.r0 ?e'
    Pop $1
    ${If} $0 == 0
      ${If} $1 == 87
        Return
      ${EndIf}
      Goto handoff_failed
    ${EndIf}
    System::Call 'kernel32::WaitForSingleObject(p r0, i 0) i.r1'
    System::Call 'kernel32::CloseHandle(p r0)'
    ${If} $1 == 0
      Return
    ${EndIf}
    ${If} $1 != 258
      Goto handoff_failed
    ${EndIf}
  handoff_pending:
    IntOp $2 $2 + 1
    ${If} $2 >= 450
      Goto handoff_failed
    ${EndIf}
    Sleep 100
    Goto handoff_wait
  handoff_cancelled:
    SetErrorLevel 2
    Abort
  handoff_failed:
    SetErrorLevel 67
    Abort
FunctionEnd

Function ShutdownExisting
  ${If} $ExistingDir == ""
    Return
  ${EndIf}
  ; Request normal exit. The GUI restores its proxy and stops its own core.
  ; Never extract/run a second GUI executable or force-kill other processes.
  IfFileExists "$ExistingDir\cor.exe" 0 no_cli_shutdown
    nsExec::ExecToLog '"$ExistingDir\cor.exe" --quiet --timeout 15 stop'
    Pop $0
  no_cli_shutdown:
  System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "${APP_MUTEX}") p.r0 ?e'
  Pop $1
  ${If} $0 == 0
    ${If} $1 == 2
      Return
    ${EndIf}
    Goto shutdown_failed
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r0)'
  System::Call 'kernel32::OpenEventW(i 2, i 0, w "${APP_EXIT_EVENT}") p.r0'
  ${If} $0 == 0
    Goto shutdown_failed
  ${EndIf}
  System::Call 'kernel32::SetEvent(p r0) i.r1'
  System::Call 'kernel32::CloseHandle(p r0)'
  ${If} $1 == 0
    Goto shutdown_failed
  ${EndIf}
  StrCpy $2 0
  shutdown_wait:
    System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "${APP_MUTEX}") p.r0 ?e'
    Pop $1
    ${If} $0 == 0
      ${If} $1 == 2
        Return
      ${EndIf}
      Goto shutdown_failed
    ${EndIf}
    System::Call 'kernel32::CloseHandle(p r0)'
    Sleep 250
    IntOp $2 $2 + 1
    IntCmp $2 60 shutdown_failed shutdown_wait shutdown_failed
  shutdown_failed:
    IfSilent shutdown_silent shutdown_prompt
    shutdown_prompt:
      MessageBox MB_OK|MB_ICONSTOP "$(InstallerShutdownFailed)"
    shutdown_silent:
    SetErrorLevel 5
    Abort
FunctionEnd

Function RemoveExisting
  ${If} $ExistingDir != ""
      IfFileExists "$ExistingDir\uninstall.exe" 0 uninstall_failed
      ClearErrors
      ExecWait '"$ExistingDir\uninstall.exe" /S _?=$ExistingDir' $ResultCode
      IfErrors uninstall_failed
      ${If} $ResultCode != 0
        Goto uninstall_failed
      ${EndIf}
      ${If} $LegacyInstall == 1
        ReadRegStr $0 HKCU "${LEGACY_KEY}" "InstallLocation"
      ${Else}
        ReadRegStr $0 ${PRODUCT_HIVE} "${PRODUCT_KEY}" "InstallLocation"
      ${EndIf}
      ${If} $0 != ""
        Goto uninstall_failed
      ${EndIf}
      Delete "$ExistingDir\uninstall.exe"
      RMDir "$ExistingDir"
      Goto removal_done
    uninstall_failed:
      MessageBox MB_OK|MB_ICONSTOP "$(InstallerRemoveOldFailed)"
      SetErrorLevel 5
      Abort
  ${EndIf}
  removal_done:
FunctionEnd

Section "Clash of Rust" MainSection
  Call ShutdownExisting
  !insertmacro CheckRunning pre_replace_
  ${If} $UpdateMode == 0
    Call RemoveExisting
  ${EndIf}
  !insertmacro CheckRunning install_
  StrCpy $InstallStage "preflight"
  StrCpy $InstallFailureCode 68
  !insertmacro Payload PreflightFile
  !insertmacro PreflightFile "" "." "uninstall.exe"
  ${If} $UpdateMode == 1
    ClearErrors
    Rename "$INSTDIR\clash-of-rust.exe" "$INSTDIR\clash-of-rust.update-backup.exe"
    ${If} ${Errors}
      SetErrorLevel 61
      Abort
    ${EndIf}
    StrCpy $UpdateBackup 1
    ; A failed update must restore the matching owner and renderer together.
    ; Older releases have no separate renderer; remove the new helper on rollback.
    StrCpy $UpdateUiBackup 2
    IfFileExists "$INSTDIR\clash-desktop-ui.exe" 0 ui_backup_ready
      ClearErrors
      Rename "$INSTDIR\clash-desktop-ui.exe" "$INSTDIR\clash-desktop-ui.update-backup.exe"
      ${If} ${Errors}
        StrCpy $UpdateUiBackup 0
        Call RestoreUpdate
        SetErrorLevel 62
        Abort
      ${EndIf}
      StrCpy $UpdateUiBackup 1
    ui_backup_ready:
  ${EndIf}
  SetErrorLevel 6
  StrCpy $InstallStage "extract"
  StrCpy $InstallFailureCode 6
  SetRegView 64
    SetShellVarContext all
  SetOverwrite try
  !insertmacro Payload ExtractFile
  SetOutPath "$INSTDIR"
  StrCpy $InstallStage "uninstaller"
  StrCpy $InstallFile "./uninstall.exe"
  StrCpy $InstallWin32Error 0
  StrCpy $InstallFailureCode 64
  ClearErrors
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ${If} ${Errors}
    Call FailInstallWrite
  ${EndIf}
  ; The installer's existing administrator grant registers the demand-start
  ; service once. Ordinary GUI launches and TUN switches never elevate it.
  ClearErrors
  StrCpy $0 1
  ExecWait '"$INSTDIR\clash-tun-launcher.exe" --windows-service-install' $0
  ${If} ${Errors}
  ${OrIf} $0 != 0
    Call RestoreUpdate
    SetErrorLevel 65
    Abort
  ${EndIf}
    ${If} $KeepAutostart == 1
      ; Native helper registers a least-privilege user logon task. It preserves
      ; a Run fallback if scheduling is disabled or unavailable.
      ExecWait '"$INSTDIR\clash-of-rust.exe" --autostart-enable' $0
    ${EndIf}
  WriteRegStr ${PRODUCT_HIVE} "${PRODUCT_KEY}" "DisplayName" "Clash of Rust"
  WriteRegStr ${PRODUCT_HIVE} "${PRODUCT_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr ${PRODUCT_HIVE} "${PRODUCT_KEY}" "Publisher" "Clash of Rust contributors"
  WriteRegStr ${PRODUCT_HIVE} "${PRODUCT_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr ${PRODUCT_HIVE} "${PRODUCT_KEY}" "DisplayIcon" "$INSTDIR\resources\clash-of-rust-${APP_VERSION}.ico"
  WriteRegStr ${PRODUCT_HIVE} "${PRODUCT_KEY}" "UninstallString" '$\"$INSTDIR\uninstall.exe$\"'
  WriteRegStr ${PRODUCT_HIVE} "${PRODUCT_KEY}" "QuietUninstallString" '$\"$INSTDIR\uninstall.exe$\" /S'
  WriteRegDWORD ${PRODUCT_HIVE} "${PRODUCT_KEY}" "NoModify" 1
  WriteRegDWORD ${PRODUCT_HIVE} "${PRODUCT_KEY}" "NoRepair" 1
  ${If} ${Errors}
    Call RestoreUpdate
    SetErrorLevel 66
    Abort
  ${EndIf}
    ${If} $UpdateMode == 1
      ; Refresh existing links to use the new version's icon.
      Call CreateShortcuts
    ${EndIf}
  ${If} $UpdateBackup == 1
    Delete "$INSTDIR\clash-of-rust.update-backup.exe"
    ${If} $UpdateUiBackup == 1
      Delete "$INSTDIR\clash-desktop-ui.update-backup.exe"
    ${EndIf}
    StrCpy $UpdateBackup 0
    StrCpy $UpdateUiBackup 0
  ${EndIf}
  IfSilent apply_silent_cli_path cli_path_ready
  apply_silent_cli_path:
    Call ApplyCliPathOption
  cli_path_ready:
  SetErrorLevel 0
SectionEnd

Function RestoreUpdate
  ${If} $UpdateBackup == 1
    ${If} $UpdateUiBackup != 0
      Delete "$INSTDIR\clash-desktop-ui.exe"
      ${If} $UpdateUiBackup == 1
        Rename "$INSTDIR\clash-desktop-ui.update-backup.exe" "$INSTDIR\clash-desktop-ui.exe"
      ${EndIf}
      StrCpy $UpdateUiBackup 0
    ${EndIf}
    Delete "$INSTDIR\clash-of-rust.exe"
    Rename "$INSTDIR\clash-of-rust.update-backup.exe" "$INSTDIR\clash-of-rust.exe"
    StrCpy $UpdateBackup 0
  ${EndIf}
FunctionEnd

Function .onInstFailed
  Call RestoreUpdate
FunctionEnd

Function un.onInit
  SetRegView 64
  ; Neither upgrades nor ordinary silent uninstall opt into deleting data.
  StrCpy $DeleteUserData ${BST_UNCHECKED}
  StrCpy $UserDataDir ""
    SetShellVarContext all
    ; Unlike shell variables, this is not redirected to ProgramData by the
    ; all-users shortcut context. Match Store::discover's ProjectDirs path.
    GetKnownFolderPath $0 {F1B32785-6FBA-4FCF-9D55-7B8E7F157091} ; FOLDERID_LocalAppData
    ${If} $0 != ""
      StrCpy $UserDataDir "$0\clash-of-rust\ClashOfRust"
    ${EndIf}
  !insertmacro CheckRunning uninit_
FunctionEnd

Function un.DataOptions
  !insertmacro MUI_HEADER_TEXT "$(InstallerDataTitle)" "$(InstallerDataDescription)"
  nsDialogs::Create 1018
  Pop $DataOptionsDialog
  ${If} $DataOptionsDialog == error
    Abort
  ${EndIf}
  ${NSD_CreateCheckbox} 0 12u 100% 14u "$(InstallerDeleteData)"
  Pop $DeleteDataCheckbox
  ${NSD_SetState} $DeleteDataCheckbox $DeleteUserData
  ${NSD_CreateLabel} 0 40u 100% 14u "$(InstallerDeleteDirectory)"
  Pop $0
  ${If} $UserDataDir == ""
    EnableWindow $DeleteDataCheckbox 0
    ${NSD_CreateLabel} 0 62u 100% 24u "$(InstallerKeepUnknownDirectory)"
    Pop $0
  ${Else}
    ${NSD_CreateLabel} 0 62u 100% 24u "$UserDataDir"
    Pop $0
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function un.DataOptionsLeave
  ${NSD_GetState} $DeleteDataCheckbox $DeleteUserData
FunctionEnd

Function un.RemoveUserData
  ${If} $DeleteUserData != ${BST_CHECKED}
    Return
  ${EndIf}
  ${If} $UserDataDir == ""
    Return
  ${EndIf}
  ; Only this application's fixed per-user directory is eligible. Never use
  ; an environment override or recursively remove the installation directory.
  IfFileExists "$UserDataDir" 0 data_removed
  ClearErrors
  RMDir /r "$UserDataDir"
  ${If} ${Errors}
    IfSilent data_remove_failed data_remove_prompt
    data_remove_prompt:
      MessageBox MB_OK|MB_ICONSTOP "$(InstallerDeleteDataFailed)"
    data_remove_failed:
      SetErrorLevel 7
      Abort
  ${EndIf}
  data_removed:
FunctionEnd

!macro DeleteUninstallShortcuts
  Delete "$SMPROGRAMS\Clash of Rust\${INSTALLER_UNINSTALL_SHORTCUT_EN}.lnk"
  Delete "$SMPROGRAMS\Clash of Rust\${INSTALLER_UNINSTALL_SHORTCUT_ZH_CN}.lnk"
!macroend

Function CreateShortcuts
  SetShellVarContext all
  CreateDirectory "$SMPROGRAMS\Clash of Rust"
  CreateShortcut "$SMPROGRAMS\Clash of Rust\Clash of Rust.lnk" "$INSTDIR\clash-of-rust.exe" "" "$INSTDIR\resources\clash-of-rust-${APP_VERSION}.ico" 0
  !insertmacro DeleteUninstallShortcuts
  CreateShortcut "$SMPROGRAMS\Clash of Rust\$(InstallerUninstallShortcut).lnk" "$INSTDIR\uninstall.exe" "" "$INSTDIR\resources\clash-of-rust-${APP_VERSION}.ico" 0
  CreateShortcut "$DESKTOP\Clash of Rust.lnk" "$INSTDIR\clash-of-rust.exe" "" "$INSTDIR\resources\clash-of-rust-${APP_VERSION}.ico" 0
  System::Call 'shell32::SHChangeNotify(l 0x08000000, i 0, p 0, p 0)'
FunctionEnd

Section "Uninstall"
  SetRegView 64
    SetShellVarContext all
  ; Always check again: the app could have started while the wizard was open.
  !insertmacro CheckRunning unsection_
  ; Delete only files owned by this package. Data deletion requires opt-in.
  IfFileExists "$INSTDIR\cor.exe" 0 cli_removed
    nsExec::ExecToLog '"$INSTDIR\cor.exe" --quiet --timeout 30 stop'
    Pop $0
    ${If} $0 != 0
      MessageBox MB_OK|MB_ICONSTOP "$(InstallerStopCliFailed)"
      SetErrorLevel 6
      Abort
    ${EndIf}
    nsExec::ExecToLog '"$INSTDIR\cor.exe" --quiet --yes service remove'
    Pop $0
    ${If} $0 != 0
      MessageBox MB_OK|MB_ICONSTOP "$(InstallerRemoveCliAutostartFailed)"
      SetErrorLevel 6
      Abort
    ${EndIf}
  cli_removed:
  IfFileExists "$INSTDIR\clash-tun-launcher.exe" 0 service_removed
    ExecWait '"$INSTDIR\clash-tun-launcher.exe" --windows-service-uninstall' $0
    ${If} $0 != 0
      MessageBox MB_OK|MB_ICONSTOP "$(InstallerRemoveNetworkHelperFailed)"
      SetErrorLevel 6
      Abort
    ${EndIf}
  service_removed:
    ReadRegStr $0 HKCU "Software\ClashOfRust\Autostart" "Executable"
    ${If} $0 == "$INSTDIR\clash-of-rust.exe"
      ExecWait '"$INSTDIR\clash-of-rust.exe" --autostart-remove' $0
      ${If} $0 != 0
        MessageBox MB_OK|MB_ICONSTOP "$(InstallerRemoveAutostartFailed)"
        SetErrorLevel 6
        Abort
      ${EndIf}
    ${EndIf}
  ReadRegStr $0 ${PRODUCT_HIVE} "${PRODUCT_KEY}" "CliPathOwned"
  ${If} $0 != ""
    ClearErrors
    StrCpy $0 1
    ExecWait '"$INSTDIR\clash-tun-launcher.exe" --windows-cli-path-remove' $0
    ${If} ${Errors}
    ${OrIf} $0 != 0
      IfSilent cli_path_error
      MessageBox MB_OK|MB_ICONSTOP "$(InstallerRemoveCliPathFailed)"
      cli_path_error:
      DetailPrint "$(InstallerRemoveCliPathFailed)"
      SetErrorLevel 6
      Abort
    ${EndIf}
  ${EndIf}
  ClearErrors
  Delete "$INSTDIR\clash-of-rust.exe"
  IfErrors uninstall_locked
  Delete "$INSTDIR\clash-desktop-ui.exe"
  IfErrors uninstall_locked
  Delete "$INSTDIR\cor.exe"
  IfErrors uninstall_locked
  Delete "$INSTDIR\clash-tun-launcher.exe"
  IfErrors uninstall_locked
  Delete "$INSTDIR\resources\mihomo.exe"
  IfErrors uninstall_locked
  Delete "$INSTDIR\resources\GeoIP.dat"
  Delete "$INSTDIR\resources\GeoSite.dat"
  Delete "$INSTDIR\resources\Country.mmdb"
  Delete "$INSTDIR\resources\ASN.mmdb"
  Delete "$INSTDIR\resources\geodata.json"
  Delete "$INSTDIR\resources\core.json"
  Delete "$INSTDIR\resources\default.yaml"
  Delete "$INSTDIR\resources\settings-defaults.json"
  Delete "$INSTDIR\resources\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\resources\SourceHanSans-LICENSE.txt"
  Delete "$INSTDIR\resources\NotoEmoji-LICENSE.txt"
  Delete "$INSTDIR\resources\Twemoji-LICENSE.txt"
  Delete "$INSTDIR\resources\Unicode-LICENSE.txt"
  RMDir /r "$INSTDIR\resources\ip-check"
  Delete "$INSTDIR\resources\clash-of-rust-*.ico"
  RMDir "$INSTDIR\resources"
  Delete "$INSTDIR\LICENSE"
  ; Clean up the README shipped by older versions.
  Delete "$INSTDIR\README.md"
    Delete "$DESKTOP\Clash of Rust.lnk"
    DeleteRegKey HKCU "Software\Classes\AppUserModelId\org.clashofrust.desktop"
    DeleteRegKey HKCU "Software\Classes\clash-of-rust-notification"
    ; The runtime's per-user notification shortcut also exists for portable use.
    SetShellVarContext current
    Delete "$SMPROGRAMS\Clash of Rust\Clash of Rust.lnk"
    RMDir "$SMPROGRAMS\Clash of Rust"
    SetShellVarContext all
    ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "ClashOfRust"
    ${If} $0 == '"$INSTDIR\clash-of-rust.exe" --background'
      DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "ClashOfRust"
    ${EndIf}
    Delete "$SMPROGRAMS\Clash of Rust\Clash of Rust.lnk"
    !insertmacro DeleteUninstallShortcuts
    RMDir "$SMPROGRAMS\Clash of Rust"
  Call un.RemoveUserData
  DeleteRegKey ${PRODUCT_HIVE} "${PRODUCT_KEY}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  SetErrorLevel 0
  Goto uninstall_done
  uninstall_locked:
    IfSilent uninstall_locked_silent uninstall_locked_prompt
    uninstall_locked_prompt:
      MessageBox MB_OK|MB_ICONSTOP "$(InstallerFilesInUse)"
    uninstall_locked_silent:
      SetErrorLevel 3
      Abort
  uninstall_done:
SectionEnd
