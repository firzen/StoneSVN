; Explorer can ignore per-user COM classes in an elevated session. Install
; the extension in Program Files and register it in the machine scope, like MSI.
; Do not remove another installation's registration.
!macro StoneClass ID
  WriteRegStr HKLM "Software\Classes\CLSID\{7910b70a-56cf-41b8-aac2-65679fa1410${ID}}\InprocServer32" "" "$INSTDIR\explorer\stonesvn_explorer.dll"
  WriteRegStr HKLM "Software\Classes\CLSID\{7910b70a-56cf-41b8-aac2-65679fa1410${ID}}\InprocServer32" "ThreadingModel" "Apartment"
!macroend

!macro StoneVerb PREFIX ID ICON
  WriteRegStr HKLM "${PREFIX}\StoneSVN${ID}" "ExplorerCommandHandler" "{7910b70a-56cf-41b8-aac2-65679fa1410${ID}}"
  WriteRegStr HKLM "${PREFIX}\StoneSVN${ID}" "MultiSelectModel" "Player"
  WriteRegStr HKLM "${PREFIX}\StoneSVN${ID}" "Icon" "$INSTDIR\explorer\${ICON}.ico,0"
!macroend

!macro StoneAssociation KIND
  !insertmacro StoneVerb "Software\Classes\${KIND}\shell" 1 update
  !insertmacro StoneVerb "Software\Classes\${KIND}\shell" 2 commit
  DeleteRegValue HKLM "Software\Classes\${KIND}\shell\StoneSVN0" "ExplorerCommandHandler"
  WriteRegStr HKLM "Software\Classes\${KIND}\shell\StoneSVN0" "MUIVerb" "StoneSVN"
  WriteRegStr HKLM "Software\Classes\${KIND}\shell\StoneSVN0" "Icon" "$INSTDIR\explorer\StoneSVN.ico,0"
  WriteRegStr HKLM "Software\Classes\${KIND}\shell\StoneSVN0" "CommandStateHandler" "{7910b70a-56cf-41b8-aac2-65679fa14100}"
  WriteRegStr HKLM "Software\Classes\${KIND}\shell\StoneSVN0" "ExtendedSubCommandsKey" "StoneSVN.Menu"
!macroend

!macro StoneRemoveClass ID
  DeleteRegKey HKLM "Software\Classes\CLSID\{7910b70a-56cf-41b8-aac2-65679fa1410${ID}}"
!macroend

!macro StoneRemove ID
  DeleteRegKey HKLM "Software\Classes\*\shell\StoneSVN${ID}"
  DeleteRegKey HKLM "Software\Classes\Directory\shell\StoneSVN${ID}"
  DeleteRegKey HKLM "Software\Classes\Directory\Background\shell\StoneSVN${ID}"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  SetRegView 64
  ReadRegStr $0 HKLM "Software\Classes\CLSID\{7910b70a-56cf-41b8-aac2-65679fa14100}\InprocServer32" ""
  ${If} $0 == "$INSTDIR\explorer\stonesvn_explorer.dll"
    !insertmacro StoneRemove 0
    !insertmacro StoneRemove 1
    !insertmacro StoneRemove 2
    DeleteRegKey HKLM "Software\Classes\StoneSVN.Menu"
    !insertmacro StoneRemoveClass 0
    !insertmacro StoneRemoveClass 1
    !insertmacro StoneRemoveClass 2
    !insertmacro StoneRemoveClass 3
    !insertmacro StoneRemoveClass 4
    !insertmacro StoneRemoveClass 5
    !insertmacro StoneRemoveClass 6
    !insertmacro StoneRemoveClass 7
    !insertmacro StoneRemoveClass 8
    !insertmacro StoneRemoveClass 9
    !insertmacro StoneRemoveClass a
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ${EndIf}
!macroend

; Register the install directory in the per-user PATH so `stonesvn` works from a new terminal.
!macro NSIS_HOOK_POSTINSTALL
  SetRegView 64
  !insertmacro StoneClass 0
  !insertmacro StoneClass 1
  !insertmacro StoneClass 2
  !insertmacro StoneClass 3
  !insertmacro StoneClass 4
  !insertmacro StoneClass 5
  !insertmacro StoneClass 6
  !insertmacro StoneClass 7
  !insertmacro StoneClass 8
  !insertmacro StoneClass 9
  !insertmacro StoneClass a
  !insertmacro StoneAssociation "*"
  !insertmacro StoneAssociation "Directory"
  !insertmacro StoneAssociation "Directory\Background"
  !insertmacro StoneVerb "Software\Classes\StoneSVN.Menu\shell" 3 workspace
  !insertmacro StoneVerb "Software\Classes\StoneSVN.Menu\shell" 4 log
  !insertmacro StoneVerb "Software\Classes\StoneSVN.Menu\shell" 5 diff
  !insertmacro StoneVerb "Software\Classes\StoneSVN.Menu\shell" 6 revert
  !insertmacro StoneVerb "Software\Classes\StoneSVN.Menu\shell" 7 add
  !insertmacro StoneVerb "Software\Classes\StoneSVN.Menu\shell" 8 cleanup
  !insertmacro StoneVerb "Software\Classes\StoneSVN.Menu\shell" 9 properties
  !insertmacro StoneVerb "Software\Classes\StoneSVN.Menu\shell" a checkout
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  nsExec::Exec `powershell -NoProfile -ExecutionPolicy Bypass -Command "$$d='$INSTDIR'; $$p=[Environment]::GetEnvironmentVariable('Path','User'); $$parts=@(); if ($$p) { $$parts=$$p.Split(';') | Where-Object { $$_ -and $$_.TrimEnd('\') -ne $$d.TrimEnd('\') } }; [Environment]::SetEnvironmentVariable('Path', (@($$parts) + $$d) -join ';', 'User')"`
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  nsExec::Exec `powershell -NoProfile -ExecutionPolicy Bypass -Command "$$d='$INSTDIR'; $$p=[Environment]::GetEnvironmentVariable('Path','User'); if ($$p) { $$parts=$$p.Split(';') | Where-Object { $$_ -and $$_.TrimEnd('\') -ne $$d.TrimEnd('\') }; [Environment]::SetEnvironmentVariable('Path', ($$parts -join ';'), 'User') }"`
!macroend
