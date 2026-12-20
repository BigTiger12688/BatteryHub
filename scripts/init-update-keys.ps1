#requires -Version 7.2
# Local only. Refuse to replace any existing identity or create a key
# for a repository which already has its public key checked in.
. (Join-Path $PSScriptRoot 'update-keys.ps1')
[void][IO.Directory]::CreateDirectory($signingRoot)
[void][IO.Directory]::CreateDirectory($publicRoot)
foreach ($purpose in @('software','library')) {
    $securePath = Join-Path $signingRoot "$purpose.dpapi"
    $publicPath = Join-Path $publicRoot "$purpose.pub"
    if ([IO.File]::Exists($securePath)) {
        $privateKey = Read-UpdatePrivateKey $purpose
    } else {
        if ([IO.File]::Exists($publicPath)) { throw "No matching local $purpose key. Refusing to rotate." }
        $privateKey = Invoke-UpdateKeyTool -Arguments @('generate')
        try {
            $protected = [Security.Cryptography.ProtectedData]::Protect($privateKey, $null, 'CurrentUser')
            $stream = [IO.File]::Open($securePath, 'CreateNew', 'Write', 'None')
            try { $stream.Write($protected, 0, $protected.Length); $stream.Flush($true) }
            finally { $stream.Dispose() }
        } finally {
            [Array]::Clear($privateKey, 0, $privateKey.Length)
        }
        $privateKey = Read-UpdatePrivateKey $purpose
    }
    try {
        $public = Get-UpdatePublicKey $privateKey
        if ([IO.File]::Exists($publicPath)) {
            if ([IO.File]::ReadAllText($publicPath).Trim() -ne $public) { throw "Mismatched $purpose signing identity." }
        } else {
            $encoded = [Text.Encoding]::ASCII.GetBytes($public + [Environment]::NewLine)
            $stream = [IO.File]::Open($publicPath, 'CreateNew', 'Write', 'None')
            try { $stream.Write($encoded, 0, $encoded.Length) }
            finally { $stream.Dispose() }
        }
        Write-Output "Local $purpose DPAPI key verified. Public key in keys/$purpose.pub"
    } finally {
        [Array]::Clear($privateKey, 0, $privateKey.Length)
    }
}
