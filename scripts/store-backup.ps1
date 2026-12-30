# R2 uses a public delivery domain. Only CMS envelopes and opaque audit tickets leave this runner.
function Invoke-StoreStorage([string]$Operation,[string]$Key,[string]$File) {
    if ($env:R2_ACCOUNT_ID -notmatch '^[a-f0-9]{32}$' -or !$env:AWS_ACCESS_KEY_ID -or !$env:AWS_SECRET_ACCESS_KEY) {
        throw 'Missing Store archive access'
    }
    $bucket = $env:R2_BUCKET_NAME ?? 'batteryhub'
    if (!$bucket) { $bucket='batteryhub' }
    if ($bucket -notmatch '^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$' -or
        $Key -cnotmatch '^store-archive/(queue/([0-9a-f]{32}\.json)?|snapshots/[0-9a-f]{32}\.cms)$') { throw 'Invalid backup location' }
    $params = @('s3api',$Operation,'--endpoint-url',"https://$env:R2_ACCOUNT_ID.r2.cloudflarestorage.com",
        '--bucket',$bucket,'--output','json','--no-cli-pager')
    if ($Operation -eq 'list-objects-v2') { $params += @('--prefix',$Key) }
    else { $params += @('--key',$Key) }
    switch ($Operation) {
        'put-object' { $params += @('--body',$File,'--cache-control','no-store','--content-type','application/octet-stream') }
        'get-object' { $params += $File }
        'delete-object' { if (!$Key.StartsWith('store-archive/queue/')) { throw 'Cannot delete Store snapshots' } }
        'list-objects-v2' {}
        default { throw 'Unexpected archive operation' }
    }
    $result = & aws @params
    if ($LASTEXITCODE) { throw "Store archive $Operation failed" }
    if ($Operation -eq 'list-objects-v2') { return ($result | ConvertFrom-Json).Contents.Key }
}

function Write-StoreObject([string]$Key,[string]$Text) {
    $tmp = [IO.Path]::GetTempFileName()
    $copy = [IO.Path]::GetTempFileName()
    try {
        [IO.File]::WriteAllText($tmp,$Text)
        Invoke-StoreStorage put-object $Key $tmp
        Invoke-StoreStorage get-object $Key $copy
        if ((Get-FileHash $tmp).Hash -cne (Get-FileHash $copy).Hash) { throw 'Store archive readback mismatch' }
    } finally { Remove-Item -LiteralPath $tmp,$copy -Force }
}

function Save-StoreSnapshot($Snapshot,[string]$SubmissionId,[string]$Phase,[string]$PackageVersion) {
    $cert = [Security.Cryptography.X509Certificates.X509Certificate2]::CreateFromPem(
        (Get-Content -Raw -LiteralPath "$PSScriptRoot/store-recovery.pem"))
    if ($cert.NotAfter -le (Get-Date)) { throw 'Store archive certificate has expired' }
    $data = [ordered]@{product='9NZNK4HHV1Z3';submission=$SubmissionId;phase=$Phase;version=$PackageVersion
        time=[datetime]::UtcNow.ToString('o');snapshot=$Snapshot}
    $cipher = Protect-CmsMessage -To $cert -Content (ConvertTo-Json -InputObject $data -Depth 100 -Compress -WarningAction Stop)
    if (!$cipher.StartsWith('-----BEGIN CMS-----')) { throw 'Store snapshot encryption failed' }
    $key = 'store-archive/snapshots/'+[guid]::NewGuid().ToString('N')+'.cms'
    Write-StoreObject $key $cipher
    Write-Host "Verified encrypted Store backup: $Phase ($PackageVersion) $key"
}

function Add-StoreAudit($Snapshot,$Id,$Version) {
    $key = 'store-archive/queue/'+[guid]::NewGuid().ToString('N')+'.json'
    $ticket = @{id=[string]$Id;version=[string]$Version;digest=(Get-StoreDigest $Snapshot);created=[datetime]::UtcNow.ToString('o')}
    Write-StoreObject $key ($ticket | ConvertTo-Json -Compress)
}

function Test-StoreStatus($Result) {
    if (!$Result.status -or $Result.status -match 'Failed|Canceled|Rejected' -or $Result.statusDetails.errors) {
        throw "Check Store submission in Partner Center. State: $($Result.status)"
    }
}

function Invoke-StoreAudit {
    $failures = @()
    foreach ($key in (Invoke-StoreStorage list-objects-v2 'store-archive/queue/')) {
        if (!$key) { continue }
        $tmp = [IO.Path]::GetTempFileName()
        try {
            Invoke-StoreStorage get-object $key $tmp
            $ticket = Get-Content -Raw -LiteralPath $tmp | ConvertFrom-Json
            if ($ticket.id -notmatch '^\d+$' -or $ticket.version -notmatch '^\d+\.\d+\.\d+\.0$' -or
                $ticket.digest -notmatch '^[a-f0-9]{64}$') { throw 'Invalid Store audit ticket' }
            $path = "/submissions/$($ticket.id)"
            $status = Invoke-StoreApi GET "$path/status"
            Test-StoreStatus $status
            if ($status.status -ne 'Published') {
                if ((Get-Date) -gt ([datetime]$ticket.created).AddDays(7)) { throw 'Store audit waiting for over seven days' }
                Write-Host "Awaiting publication: $($ticket.version) $($status.status)"
                continue
            }
            $published = Invoke-StoreApi GET $path
            $actual = Get-StoreSnapshot $published
            $matchesTicket = (Get-StoreDigest $actual) -ceq $ticket.digest
            if (!$matchesTicket -and (Test-FreePricingFlag $actual)) {
                # Check the only other boolean value against the original digest.
                $alternate = Get-StoreSnapshot $published
                $alternate.pricing.isAdvancedPricingModel = !$actual.pricing.isAdvancedPricingModel
                $matchesTicket = (Get-StoreDigest $alternate) -ceq $ticket.digest
            }
            if ($published.id -ne $ticket.id -or (Get-CurrentVersion $published) -ne [version]$ticket.version -or !$matchesTicket) {
                Save-StoreSnapshot $actual $ticket.id mismatch $ticket.version
                throw "Published Store metadata or package differs for $($ticket.version)"
            }
            Save-StoreSnapshot $actual $ticket.id published $ticket.version
            Invoke-StoreStorage delete-object $key
            Write-Host "Verified published Store package and listings: $($ticket.version)"
        } catch { $failures += $_.Exception.Message }
        finally { Remove-Item -LiteralPath $tmp -Force }
    }
    if ($failures) { throw ($failures -join '; ') }
}
