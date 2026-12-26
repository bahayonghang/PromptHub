; NSIS 3.13, x86 Unicode stub with an x64 application payload.
; makensis /DSource=<stage> /DVersion=1.0.0 /DOutput=<setup.exe> installer.nsi
Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetDateSave off
CRCCheck force

!include FileFunc.nsh
!include x64.nsh
!include WinCore.nsh
!include Win\COM.nsh
!include Win\Propkey.nsh

Name "PromptHub"
OutFile "${Output}"
Icon "${Source}\icon.ico"
UninstallIcon "${Source}\icon.ico"
InstallDir "$LOCALAPPDATA\PromptHub"
InstallDirRegKey HKCU "Software\prompthub\PromptHub" ""
VIProductVersion "${Version}.0"
VIAddVersionKey ProductName "PromptHub"
VIAddVersionKey FileDescription "PromptHub"
VIAddVersionKey FileVersion "${Version}"
VIAddVersionKey ProductVersion "${Version}"
VIAddVersionKey LegalCopyright ""

Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

!define History "Software\prompthub\PromptHub"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall"
!define Product "${ARP}\PromptHub"
!define Backup "${ARP}\PromptHub.previous"
!define Stage "$INSTDIR\.prompthub-next"
!define Menu "$SMPROGRAMS\PromptHub.lnk"
!define Desktop "$DESKTOP\PromptHub.lnk"
!define VolumeError "Use a local NTFS drive with Windows file transactions enabled. Setup cannot safely switch the PromptHub programs here."
!define BusyError "Exit PromptHub (including the tray) and its helper before continuing. Setup could not confirm they are stopped."
!define RegistryError "Another installation or an incomplete PromptHub registration was found. Repair it or remove it in Windows Settings before continuing."

Var Existing
Var HasLauncher
Var Transaction
Var Failure
Var SkipLinks
Var Updating
Var AddedMenu
Var AddedDesktop

!macro Fail message
  SetErrorLevel 2
  MessageBox MB_ICONSTOP|MB_OK "${message}" /SD IDOK
  Abort "${message}"
!macroend

; Read through the same view used during enumeration. Only absent or non-text
; values are irrelevant; an unreadable branch isn't proof of a clean machine.
!define /math BufferBytes ${NSIS_MAX_STRLEN} * 2
!macro ReadIdentity field flags
  System::Call 'advapi32::RegGetValueW(p r0, w r3, w "${field}", i ${flags}, p 0, w .r4, *i ${BufferBytes}) i.r1'
  ${If} $1 = 2
  ${OrIf} $1 = 1630
    StrCpy $4 ""
  ${ElseIf} $1 != 0
    Goto invalid
  ${EndIf}
!macroend

; HKCU\Software is shared between WOW64 views. Both HKLM views can
; independently shadow discovery, including broken or renamed MSI entries.
!macro Scan hive mask flags
  System::Call 'advapi32::RegOpenKeyExW(p ${${hive}}, w "${ARP}", i 0, i ${mask}, *p .r0) i.r1'
  ${If} $1 != 2 ; missing parent on a fresh account
    IntCmp $1 0 0 invalid invalid
    StrCpy $2 0
    ${Do}
      System::Call 'advapi32::RegEnumKeyExW(p r0, i r2, w .r3, *i ${NSIS_MAX_STRLEN}, p 0, p 0, p 0, p 0) i.r1'
      ${IfThen} $1 = 259 ${|} ${ExitDo} ${|}
      IntCmp $1 0 0 invalid invalid
      IntOp $2 $2 + 1
      StrCmp $3 "PromptHub.previous" invalid
      ${If} $3 == "PromptHub"
        !if "${hive}" == "HKCU"
          StrCpy $Existing 1
          ${Continue}
        !else
          Goto invalid
        !endif
      ${EndIf}
      !insertmacro ReadIdentity DisplayName ${flags}
      StrCmp $4 "PromptHub" invalid
      !insertmacro ReadIdentity Publisher ${flags}
      StrCmp $4 "prompthub" invalid
      !insertmacro ReadIdentity InstallLocation ${flags}
      StrCmp $4 '"$INSTDIR"' invalid
      StrCmp $4 "$INSTDIR" invalid
    ${Loop}
    System::Call 'advapi32::RegCloseKey(p r0)'
  ${EndIf}
!macroend

!macro RequireField name expected
  ReadRegStr $0 HKCU "${Product}" "${name}"
  StrCmpS $0 '${expected}' 0 invalid
!macroend

!macro RequireFile name type
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR\${name}") i.r0'
  IntOp $0 $0 & 0x410 ; directories and reparse points are never payloads
  IntCmp $0 0 0 invalid invalid
  !if "${type}" == "text"
    ClearErrors
    FileOpen $0 "$INSTDIR\${name}" r
    IfErrors invalid
    FileSeek $0 0 END $1
    FileClose $0
    IntCmp $1 0 invalid invalid
  !else
    System::Call 'kernel32::GetBinaryTypeW(w "$INSTDIR\${name}", *i .r1) i.r0'
    StrCmp $0 1 0 invalid
    StrCmp $1 ${type} 0 invalid
  !endif
!macroend

!macro Both prefix init
Function ${init}
  SetShellVarContext current
  SetRegView 64
  ${IfNot} ${IsNativeAMD64}
    !insertmacro Fail "This PromptHub package requires x64 Windows."
  ${EndIf}
  ; Keep this handle until process exit, including rollback and cleanup.
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Global\com.prompthub.desktop.NSIS") p.r0 ?e'
  Pop $1
  ${If} $0 = 0
  ${OrIf} $1 = 183
    !insertmacro Fail "Another PromptHub setup is running."
  ${EndIf}
  ${GetParameters} $0
  ${GetOptions} $0 "/P" $1
  IfErrors +2
    SetSilent silent
  ${GetOptions} $0 "/UPDATE" $1
  IfErrors +2
    StrCpy $Updating 1
  !if "${prefix}" == ""
    ${GetOptions} $0 "/NS" $1
    IfErrors +2
      StrCpy $SkipLinks 1
  !endif
FunctionEnd

; Toolhelp sees hidden/tray processes and both desktop generations. An
; incomplete snapshot is not proof of exit. No window messages or termination.
Function ${prefix}CheckStopped
  System::Call 'kernel32::CreateToolhelp32Snapshot(i 2, i 0) p.r0'
  StrCmp $0 -1 busy
  ; PROCESSENTRY32W, including ULONG_PTR th32DefaultHeapID.
  System::Call '*(&l4, i, i, p, i, i, i, i, i, &w260) p.r1'
  System::Call 'kernel32::Process32FirstW(p r0, p r1) i.r2'
  StrCmp $2 0 close
  ${Do}
    System::Call '*$1(i, i, i, p, i, i, i, i, i, &w260 .r3)'
    StrCmp $3 "prompthub.exe" close
    StrCmp $3 "prompthub-native.exe" close
    StrCmp $3 "prompthub-helper.exe" close
    System::Call 'kernel32::Process32NextW(p r0, p r1) i.r2 ?e'
    Pop $3
    ${If} $2 = 0
      StrCmp $3 18 0 close ; ERROR_NO_MORE_FILES
      System::Free $1
      System::Call 'kernel32::CloseHandle(p r0)'
      ClearErrors
      Return
    ${EndIf}
  ${Loop}
close:
  System::Free $1
  System::Call 'kernel32::CloseHandle(p r0)'
busy:
  StrCpy $Failure "${BusyError}"
  SetErrors
FunctionEnd

Function ${prefix}Preflight
  Call ${prefix}CheckStopped
  IfErrors fail
  StrCpy $Failure "Choose an absolute application folder shorter than 216 characters, not a drive root."
  GetFullPathName $0 "$INSTDIR"
  StrCmp $0 "$INSTDIR" 0 fail
  StrLen $1 $INSTDIR
  IntCmp $1 3 fail fail
  IntCmp $1 216 fail 0 fail
  StrCpy $Failure "${VolumeError}"
  System::Call 'kernel32::GetVolumePathNameW(w "$INSTDIR", w .r0, i ${NSIS_MAX_STRLEN}) i.r1'
  StrCmp $1 0 fail
  System::Call 'kernel32::GetDriveTypeW(w r0) i.r1'
  StrCmp $1 3 0 fail
  System::Call 'kernel32::GetVolumeInformationW(w r0, p 0, i 0, p 0, p 0, *i .r1, w .r2, i ${NSIS_MAX_STRLEN}) i.r3'
  StrCmp $3 0 fail
  StrCmp $2 "NTFS" 0 fail
  IntOp $1 $1 & 0x00200000 ; FILE_SUPPORTS_TRANSACTIONS
  StrCmp $1 0 fail
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i.r0 ?e'
  Pop $1
  ${If} $0 = -1
    StrCmp $1 2 +2
    StrCmp $1 3 0 fail
  ${Else}
    IntOp $0 $0 & 0x410
    IntCmp $0 16 0 fail fail
  ${EndIf}

  StrCpy $Existing 0
  StrCpy $HasLauncher 0
  System::Call 'msi::MsiEnumRelatedProductsW(w "{EE444147-0F98-5A7B-8173-4FD1973E1CDF}", i 0, i 0, w .r0) i.r1'
  StrCmp $1 259 0 invalid
  ; KEY_READ plus the view; RRF_NOEXPAND | SZ | EXPAND_SZ plus the view.
  !insertmacro Scan HKLM 0x20219 0x10020006
  !insertmacro Scan HKLM 0x20119 0x10010006
  !insertmacro Scan HKCU 0x20119 0x10010006
  ClearErrors
  ReadRegStr $0 HKCU "${History}" "InstallDir"
  IfErrors +2
    Goto invalid ; MSI pointer, even if its ARP entry is gone
  ClearErrors
  ReadRegStr $0 HKCU "${History}" ""
  ${IfNot} ${Errors}
    StrCmp $Existing 1 0 invalid
  ${EndIf}
  IfFileExists "${Stage}" invalid
  ${If} $Existing = 1
    StrCmp $0 "$INSTDIR" 0 invalid
    !insertmacro RequireField DisplayName "PromptHub"
    !insertmacro RequireField Publisher "prompthub"
    !insertmacro RequireField MainBinaryName "prompthub.exe"
    !insertmacro RequireField InstallLocation '"$INSTDIR"'
    !insertmacro RequireField UninstallString '"$INSTDIR\uninstall.exe"'
    ReadRegStr $0 HKCU "${Product}" "DisplayVersion"
    StrCmp $0 "" invalid
    ; Both programs are x64; both generations use a 32-bit NSIS uninstaller.
    !insertmacro RequireFile prompthub.exe 6
    !insertmacro RequireFile prompthub-helper.exe 6
    !insertmacro RequireFile uninstall.exe 0
    ClearErrors
    ReadRegStr $0 HKCU "${Product}" "PromptHubLauncher"
    ${IfNot} ${Errors}
      StrCmp $0 "invoke.py" 0 invalid
      !insertmacro RequireFile invoke.py text
      StrCpy $HasLauncher 1
    ${Else}
      IfFileExists "$INSTDIR\invoke.py" invalid
    ${EndIf}
  ${Else}
    !if "${prefix}" == "un."
      Goto invalid
    !else
      StrCmp $0 "" 0 invalid
      StrCmp $Updating 1 invalid
      IfFileExists "$INSTDIR\prompthub.exe" invalid
      IfFileExists "$INSTDIR\prompthub-helper.exe" invalid
      IfFileExists "$INSTDIR\uninstall.exe" invalid
      IfFileExists "$INSTDIR\invoke.py" invalid
    !endif
  ${EndIf}
  ; A transaction is mandatory: never fall back to sequential replacement.
  System::Call 'KtmW32::CreateTransaction(p 0, p 0, i 0, i 0, i 0, i 0, p 0) p.r0'
  StrCmp $0 -1 fail
  StrCmp $0 0 fail
  StrCpy $Transaction $0
  Return
invalid:
  StrCpy $Failure "${RegistryError}"
fail:
  !insertmacro Fail "$Failure"
FunctionEnd

Function ${prefix}BackOut
  System::Call 'KtmW32::RollbackTransaction(p $Transaction)'
  System::Call 'kernel32::CloseHandle(p $Transaction)'
FunctionEnd

; Keep the exact previous ARP values until the program switch commits.
Function ${prefix}SaveRegistration
  StrCpy $Failure "Could not preserve the existing PromptHub registration."
  System::Call 'advapi32::RegRenameKey(p ${HKCU}, w "${Product}", w "PromptHub.previous") i.r0'
  ClearErrors
  ${IfThen} $0 != 0 ${|} SetErrors ${|}
FunctionEnd

Function ${prefix}RestoreRegistration
  System::Call 'advapi32::RegRenameKey(p ${HKCU}, w "${Backup}", w "PromptHub") i.r0'
  ${If} $0 != 0
    StrCpy $Failure "Registration recovery failed. Preserve PromptHub.previous and repair the installation."
  ${EndIf}
FunctionEnd
!macroend

!insertmacro Both "" .onInit
!insertmacro Both "un." un.onInit

; Create only missing links. A same-path upgrade preserves the user's links,
; and uninstall checks their target instead of deleting arbitrary namesakes.
Function CreateLink
  Pop $9
  ClearErrors
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ".r8"
  StrCmp $8 0 0 failed
  ${IShellLink::SetPath} $0 '("$INSTDIR\prompthub.exe").r8'
  StrCmp $8 0 0 release
  ${IShellLink::SetWorkingDirectory} $0 '("$INSTDIR").r8'
  StrCmp $8 0 0 release
  ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}", .r1).r8'
  StrCmp $8 0 0 release
  System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID}) p.r2'
  System::Call 'shlwapi::SHStrDupW(w "com.prompthub.desktop", *p .r3) i.r8'
  ${If} $8 = 0
    System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_LPWSTR},,p r3) p.r4'
    ${IPropertyStore::SetValue} $1 '($2,$4).r8'
    System::Free $4
    System::Call 'ole32::CoTaskMemFree(p r3)'
    ${If} $8 = 0
      ${IPropertyStore::Commit} $1 ".r8"
    ${EndIf}
  ${EndIf}
  System::Free $2
  ${IUnknown::Release} $1 ""
  StrCmp $8 0 0 release
  ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}", .r1).r8'
  ${If} $8 = 0
    ${IPersistFile::Save} $1 '(r9,1).r8'
    ${IUnknown::Release} $1 ""
  ${EndIf}
release:
  ${IUnknown::Release} $0 ""
  StrCmp $8 0 0 failed
  Return
failed:
  SetErrors
FunctionEnd

!define SLGP_RAWPATH 4
Function un.RemoveLink
  Pop $9
  IfFileExists "$9" 0 done
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ".r8"
  StrCmp $8 0 0 done
  ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}", .r1).r8'
  ${If} $8 = 0
    ${IPersistFile::Load} $1 '(r9,${STGM_READ}).r8'
    ${If} $8 = 0
      ${IShellLink::GetPath} $0 '(.r2,${NSIS_MAX_STRLEN},0,${SLGP_RAWPATH}).r8'
    ${EndIf}
    ${IUnknown::Release} $1 ""
  ${EndIf}
  ${IUnknown::Release} $0 ""
  ${If} $8 = 0
  ${AndIf} $2 == "$INSTDIR\prompthub.exe"
    Delete "$9"
  ${EndIf}
done:
FunctionEnd

!macro Promote name replace
  System::Call 'kernel32::MoveFileTransactedW(w "${Stage}\${name}", w "$INSTDIR\${name}", p 0, p 0, i ${replace}, p $Transaction) i.r0'
  StrCmp $0 1 0 rollback
!macroend

Function DiscardStage
  Delete "${Stage}\prompthub.exe"
  Delete "${Stage}\prompthub-helper.exe"
  Delete "${Stage}\invoke.py"
  Delete "${Stage}\uninstall.exe"
  RMDir "${Stage}"
FunctionEnd

Section Install
  Call Preflight
  StrCpy $Failure "Could not stage the complete PromptHub package. Check the destination and available space."
  ClearErrors
  CreateDirectory "$INSTDIR"
  IfErrors abortTransaction
  System::Call 'kernel32::CreateDirectoryW(w "${Stage}", p 0) i.r0'
  StrCmp $0 1 0 abortTransaction
  SetOutPath "${Stage}"
  IfErrors rollback
  SetOverwrite try
  File "${Source}\prompthub.exe"
  IfErrors rollback
  File "${Source}\prompthub-helper.exe"
  IfErrors rollback
  File "${Source}\invoke.py"
  IfErrors rollback
  WriteUninstaller "${Stage}\uninstall.exe"
  IfErrors rollback
  SetOutPath "$INSTDIR"
  ${GetSize} "${Stage}" "/S=0K /G=0" $R0 $R1 $R2
  IfErrors rollback
  Call CheckStopped
  IfErrors rollback
  StrCpy $Failure "${VolumeError}"
  !insertmacro Promote prompthub.exe $Existing
  !insertmacro Promote prompthub-helper.exe $Existing
  !insertmacro Promote invoke.py $HasLauncher
  !insertmacro Promote uninstall.exe $Existing

  StrCpy $Failure "Could not create the PromptHub shortcuts."
  ${If} $SkipLinks != 1
  ${AndIf} $Updating != 1
    ${IfNot} ${FileExists} "${Menu}"
      Push "${Menu}"
      Call CreateLink
      IfErrors rollback
      StrCpy $AddedMenu 1
    ${EndIf}
    ${IfNot} ${FileExists} "${Desktop}"
      Push "${Desktop}"
      Call CreateLink
      IfErrors rollback
      StrCpy $AddedDesktop 1
    ${EndIf}
  ${EndIf}
  ${If} $Existing = 1
    Call SaveRegistration
    IfErrors rollback
  ${EndIf}
  StrCpy $Failure "Could not register PromptHub for this Windows account."
  ClearErrors
  WriteRegStr HKCU "${History}" "" "$INSTDIR"
  WriteRegStr HKCU "${Product}" "MainBinaryName" "prompthub.exe"
  WriteRegStr HKCU "${Product}" "PromptHubLauncher" "invoke.py"
  WriteRegStr HKCU "${Product}" "DisplayName" "PromptHub"
  WriteRegStr HKCU "${Product}" "DisplayIcon" '"$INSTDIR\prompthub.exe"'
  WriteRegStr HKCU "${Product}" "DisplayVersion" "${Version}"
  WriteRegStr HKCU "${Product}" "Publisher" "prompthub"
  WriteRegStr HKCU "${Product}" "InstallLocation" '"$INSTDIR"'
  WriteRegStr HKCU "${Product}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${Product}" "NoModify" 1
  WriteRegDWORD HKCU "${Product}" "NoRepair" 1
  WriteRegDWORD HKCU "${Product}" "EstimatedSize" $R0
  IfErrors restore
  Call CheckStopped
  IfErrors restore
  StrCpy $Failure "Could not commit the PromptHub program switch. Check for locked files and try again."
  System::Call 'KtmW32::CommitTransaction(p $Transaction) i.r0'
  StrCmp $0 1 0 restore
  System::Call 'kernel32::CloseHandle(p $Transaction)'
  ${IfThen} $Existing = 1 ${|} DeleteRegKey HKCU "${Backup}" ${|}
  RMDir "${Stage}"
  IfErrors cleanupFailed
  Goto done
restore:
  DeleteRegKey HKCU "${Product}"
  ${If} $Existing = 1
    Call RestoreRegistration
  ${Else}
    DeleteRegValue HKCU "${History}" ""
    DeleteRegKey /ifempty HKCU "${History}"
  ${EndIf}
rollback:
  ${IfThen} $AddedMenu = 1 ${|} Delete "${Menu}" ${|}
  ${IfThen} $AddedDesktop = 1 ${|} Delete "${Desktop}" ${|}
  SetOutPath "$TEMP"
  Call BackOut
  Call DiscardStage
  Goto failed
abortTransaction:
  Call BackOut
failed:
  !insertmacro Fail "$Failure"
cleanupFailed:
  !insertmacro Fail "PromptHub was switched, but cleanup failed. Repair the installation before continuing."
done:
SectionEnd

!macro RemoveProgram name
  System::Call 'kernel32::DeleteFileTransactedW(w "$INSTDIR\${name}", p $Transaction) i.r0'
  StrCmp $0 1 0 rollback
!macroend

Section Uninstall
  Call un.Preflight
  StrCpy $Failure "Could not remove the complete PromptHub package. Close any programs using its files."
  !insertmacro RemoveProgram prompthub.exe
  !insertmacro RemoveProgram prompthub-helper.exe
  !insertmacro RemoveProgram uninstall.exe
  ${If} $HasLauncher = 1
    !insertmacro RemoveProgram invoke.py
  ${EndIf}
  Call un.CheckStopped
  IfErrors rollback
  Call un.SaveRegistration
  IfErrors rollback
  System::Call 'KtmW32::CommitTransaction(p $Transaction) i.r0'
  ${If} $0 != 1
    StrCpy $Failure "Could not commit removal. The PromptHub programs have been retained."
    Call un.RestoreRegistration
    Goto rollback
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p $Transaction)'
  ClearErrors
  DeleteRegKey HKCU "${Backup}"
  DeleteRegValue HKCU "${History}" ""
  IfErrors incomplete
  DeleteRegKey /ifempty HKCU "${History}"
  DeleteRegKey /ifempty HKCU "Software\prompthub"
  ${If} $Updating != 1
    Push "${Menu}"
    Call un.RemoveLink
    Push "${Desktop}"
    Call un.RemoveLink
    ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "PromptHub"
    ${If} $0 == '"$INSTDIR\prompthub.exe"'
      DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "PromptHub"
    ${EndIf}
  ${EndIf}
  ; Never recurse into a chosen location or follow the application data pointer.
  RMDir "$INSTDIR"
  Goto done
rollback:
  Call un.BackOut
  !insertmacro Fail "$Failure"
incomplete:
  !insertmacro Fail "PromptHub programs were removed, but Windows registration cleanup failed."
done:
SectionEnd
