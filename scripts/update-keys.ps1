#requires -Version 7.2
# Ed25519 keys stay on this Windows user's machine. Pass private DER only
# through a redirected binary pipe, never arguments, files or shell output.
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Signing requires Windows CurrentUser DPAPI.' }
$signingRoot = Join-Path $env:LOCALAPPDATA 'BatteryHub-Signing'
$publicRoot = Join-Path (Split-Path -Parent $PSScriptRoot) 'keys'
$nodePath = (Get-Command node.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source

function Invoke-UpdateKeyTool {
    param([string[]]$Arguments, [byte[]]$Bytes)
    $start = [Diagnostics.ProcessStartInfo]::new($nodePath)
    $start.ArgumentList.Add((Join-Path $PSScriptRoot 'update-key-tool.cjs'))
    [void]$start.Environment.Remove('NODE_OPTIONS')
    [void]$start.Environment.Remove('NODE_PATH')
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($arg in $Arguments) { $start.ArgumentList.Add($arg) }
    $process = [Diagnostics.Process]::Start($start)
    $result = [IO.MemoryStream]::new()
    try {
        $err = $process.StandardError.ReadToEndAsync()
        if ($Bytes) { $process.StandardInput.BaseStream.Write($Bytes, 0, $Bytes.Length) }
        $process.StandardInput.Close()
        $process.StandardOutput.BaseStream.CopyTo($result)
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw "Signing tool failed ($($process.ExitCode)): $($err.Result)" }
        return ,$result.ToArray()
    } finally {
        [Array]::Clear($result.GetBuffer(), 0, $result.Capacity)
        $result.Dispose()
        $process.Dispose()
    }
}

function Get-UpdatePublicKey {
    param([byte[]]$PrivateKey)
    $der = Invoke-UpdateKeyTool -Arguments @('public') -Bytes $PrivateKey
    $hex = [Convert]::ToHexString($der)
    if ($hex -cnotmatch '^302A300506032B6570032100[0-9A-F]{64}$') { throw 'Expected an Ed25519 SubjectPublicKeyInfo.' }
    return $hex.Substring(24).ToLowerInvariant()
}

function Read-UpdatePrivateKey {
    param([ValidateSet('software','library')][string]$Purpose)
    $protected = [IO.File]::ReadAllBytes((Join-Path $signingRoot "$Purpose.dpapi"))
    return ,([Security.Cryptography.ProtectedData]::Unprotect($protected, $null, 'CurrentUser'))
}

function Write-UpdateSignature {
    param([ValidateSet('software','library')][string]$Purpose, [string]$File)
    $pub = [IO.File]::ReadAllText((Join-Path $publicRoot "$Purpose.pub")).Trim()
    $privateKey = Read-UpdatePrivateKey $Purpose
    try {
        if ((Get-UpdatePublicKey $privateKey) -ne $pub) { throw "$Purpose signing key does not match this build." }
        $sig = Invoke-UpdateKeyTool -Arguments @('sign',$File) -Bytes $privateKey
        if ($sig.Length -ne 64) { throw 'Invalid Ed25519 signature length.' }
        [IO.File]::WriteAllBytes("$File.sig", $sig)
    } finally {
        [Array]::Clear($privateKey, 0, $privateKey.Length)
    }
}
