; These classes are per user. Do not remove another installation's registration.
!macro StoneCommand ID ICON
  WriteRegStr HKCU "Software\Classes\CLSID\{7910b70a-56cf-41b8-aac2-65679fa1410${ID}}\InprocServer32" "" "$INSTDIR\explorer\stonesvn_explorer.dll"
  WriteRegStr HKCU "Software\Classes\CLSID\{7910b70a-56cf-41b8-aac2-65679fa1410${ID}}\InprocServer32" "ThreadingModel" "Apartment"
  !insertmacro StoneVerb "*" ${ID} ${ICON}
  !insertmacro StoneVerb "Directory" ${ID} ${ICON}
  !insertmacro StoneVerb "Directory\Background" ${ID} ${ICON}
!macroend

!macro StoneVerb KIND ID ICON
  WriteRegStr HKCU "Software\Classes\${KIND}\shell\StoneSVN${ID}" "ExplorerCommandHandler" "{7910b70a-56cf-41b8-aac2-65679fa1410${ID}}"
  WriteRegStr HKCU "Software\Classes\${KIND}\shell\StoneSVN${ID}" "MultiSelectModel" "Player"
  WriteRegStr HKCU "Software\Classes\${KIND}\shell\StoneSVN${ID}" "Icon" "$INSTDIR\explorer\${ICON}.ico,0"
!macroend

!macro StoneRemove ID
  DeleteRegKey HKCU "Software\Classes\CLSID\{7910b70a-56cf-41b8-aac2-65679fa1410${ID}}"
  DeleteRegKey HKCU "Software\Classes\*\shell\StoneSVN${ID}"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\StoneSVN${ID}"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\StoneSVN${ID}"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  SetRegView 64
  ReadRegStr $0 HKCU "Software\Classes\CLSID\{7910b70a-56cf-41b8-aac2-65679fa14100}\InprocServer32" ""
  ${If} $0 == "$INSTDIR\explorer\stonesvn_explorer.dll"
    !insertmacro StoneRemove 0
    !insertmacro StoneRemove 1
    !insertmacro StoneRemove 2
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ${EndIf}
!macroend

; Register the install directory in the per-user PATH so `stonesvn` works from a new terminal.
!macro NSIS_HOOK_POSTINSTALL
  SetRegView 64
  !insertmacro StoneCommand 0 StoneSVN
  !insertmacro StoneCommand 1 update
  !insertmacro StoneCommand 2 commit
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  nsExec::Exec `powershell -NoProfile -ExecutionPolicy Bypass -Command "$$d='$INSTDIR'; $$p=[Environment]::GetEnvironmentVariable('Path','User'); $$parts=@(); if ($$p) { $$parts=$$p.Split(';') | Where-Object { $$_ -and $$_.TrimEnd('\') -ne $$d.TrimEnd('\') } }; [Environment]::SetEnvironmentVariable('Path', (@($$parts) + $$d) -join ';', 'User')"`
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  nsExec::Exec `powershell -NoProfile -ExecutionPolicy Bypass -Command "$$d='$INSTDIR'; $$p=[Environment]::GetEnvironmentVariable('Path','User'); if ($$p) { $$parts=$$p.Split(';') | Where-Object { $$_ -and $$_.TrimEnd('\') -ne $$d.TrimEnd('\') }; [Environment]::SetEnvironmentVariable('Path', ($$parts -join ';'), 'User') }"`
!macroend
