param([Parameter(Mandatory)][string]$Directory, [switch]$Machine, [switch]$Removed)
$ErrorActionPreference = 'Stop'
$classes = if ($Machine) { 'HKLM:\Software\Classes' } else { 'HKCU:\Software\Classes' }
$dll = Join-Path $Directory 'explorer\stonesvn_explorer.dll'
if (!$Removed -and !(Test-Path -LiteralPath $dll)) { throw "Missing $dll" }
if (!$Removed) {
    foreach ($name in 'StoneSVN','update','commit','workspace','log','diff','revert','add','cleanup','properties','checkout') {
        $icon = Join-Path $Directory "explorer\$name.ico"
        if (!(Test-Path -LiteralPath $icon -PathType Leaf)) { throw "Missing $icon" }
    }
}
foreach ($id in 0..10) {
    $suffix = $id.ToString("x")
    $clsid = "{7910b70a-56cf-41b8-aac2-65679fa1410$suffix}"
    $key = "$classes\CLSID\$clsid\InprocServer32"
    $verbs = if ($id -lt 3) {
        foreach ($kind in '*','Directory','Directory\Background') { "$classes\$kind\shell\StoneSVN$suffix" }
    } else { "$classes\StoneSVN.Menu\shell\StoneSVN$suffix" }
    foreach ($verb in $verbs) {
        if ($Removed) {
            if (Test-Path -LiteralPath $verb) { throw "Stale verb $verb" }
        } else {
            $entry = Get-ItemProperty -LiteralPath $verb
            if ($id -eq 0) {
                if ($entry.CommandStateHandler -ne $clsid -or $entry.ExtendedSubCommandsKey -ne 'StoneSVN.Menu' -or $entry.ExplorerCommandHandler) {
                    throw "Wrong cascading menu for $verb"
                }
            } elseif ($entry.ExplorerCommandHandler -ne $clsid) {
                throw "Wrong command for $verb"
            }
        }
    }
    if ($Removed) {
        if (Test-Path -LiteralPath $key) { throw "Stale COM registration $key" }
        continue
    }
    if ((Get-Item -LiteralPath $key).GetValue('') -ne $dll) { throw "Wrong module for $clsid" }
    $command = [Activator]::CreateInstance([type]::GetTypeFromCLSID([guid]$clsid))
    $unknown = [Runtime.InteropServices.Marshal]::GetIUnknownForObject($command)
    $iid = [guid]'a08ce4d0-fa25-44ab-b57c-c7b1c323e0b9'
    $result = [IntPtr]::Zero
    if ([Runtime.InteropServices.Marshal]::QueryInterface($unknown,[ref]$iid,[ref]$result) -ne 0) {
        throw "$clsid does not implement IExplorerCommand"
    }
    [void][Runtime.InteropServices.Marshal]::Release($result)
    [void][Runtime.InteropServices.Marshal]::Release($unknown)
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($command)
}
