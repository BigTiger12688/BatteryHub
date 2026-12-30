# Run on the protected main branch. Never execute code from the uploaded package.
[CmdletBinding(DefaultParameterSetName='Publish')]
param(
    [switch]$Widget,
    [Parameter(Mandatory,ParameterSetName='Publish')][string]$Package,
    [Parameter(ParameterSetName='Publish')][ValidatePattern('^[0-9]+$')][string]$ResumeDraft,
    [Parameter(Mandatory,ParameterSetName='Check')][switch]$CheckOnly,
    [Parameter(Mandatory,ParameterSetName='Audit')][switch]$VerifyOnly
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$readOnly = $PSCmdlet.ParameterSetName -ne 'Publish'
. "$PSScriptRoot/store-guard.ps1"
. "$PSScriptRoot/store-backup.ps1"
if ($Widget -and ($VerifyOnly -or $env:STORE_CHECK_ARCHIVE -eq 'yes')) { throw 'Main app archive only' }
$productId = if ($Widget) { '9PH2K2WKGSBD' } else { '9NZNK4HHV1Z3' }
$identityName = if ($Widget) { 'BigTiger.BatteryHubGameBarWidget' } else { 'BigTiger.BatteryHubbyBigTiger' }
# Only report known diagnostics. Never copy HTTP payloads, SAS links or release notes to the summary.
trap {
    if ($env:GITHUB_STEP_SUMMARY) {
        $reason = $_.Exception.Message
        $area = if ($Widget) { 'BatteryHub Game Bar Widget' } else { 'BatteryHub for Windows' }
        $action = if ($readOnly) { 'verification' } else { 'submission' }
        $detail = switch -Regex ($reason) {
            '^(Incomplete|Missing widget|Invalid widget|Published Store metadata|Unexpected Store changes)' { 'Listing validation failed'; break }
            '^(Partner Center|MSIX upload|Check Store submission)' { 'Partner Center request or submission failed'; break }
            'OIDC|Entra' { 'Authentication failed'; break }
            'archive|snapshot' { 'Store backup or readback failed'; break }
            'package|MSIX|manifest' { 'Package verification failed'; break }
            default { 'See the failed step for diagnostics' }
        }
        $fields = [regex]::Matches($reason,'(?i)(?:^|[ :,.])((?:[a-z]{2}(?:-[a-z]{2,4}){0,2}\.)?(?:title|description|shortDescription|features|keywords|images|screenshots|trailer|releaseNotes|invalidImage|baseListing))\b') |
            ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique
        $locales = [regex]::Matches($reason,'(?i)(?:listings\.|screenshot: |languages. Missing: )([a-z]{2}(?:-[a-z]{2,4}){0,2})\b') |
            ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique
        $lines = @("### $area — $action failed", $detail)
        if ($fields) { $lines += "Affected fields — $($fields -join ', ')" }
        if ($locales) { $lines += "Affected locales — $($locales -join ', ')" }
        if ($reason -match 'HTTP ([0-9]{3})') { $lines += "HTTP $($Matches[1])" }
        if (!$readOnly) { $lines += 'Inspect the existing submission in Partner Center before retrying.' }
        Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Value ($lines -join "`n`n") -Encoding utf8
    }
    break
}
$prefix = if ($Widget) { 'BatteryHubWidget' } else { 'BatteryHub' }
if (!$readOnly) {
    $Package = (Get-Item -LiteralPath $Package).FullName
    $name = [IO.Path]::GetFileName($Package)
    $extension = if ($Widget) { 'msixupload' } else { 'msix' }
    if ($name -cnotmatch ('^'+$prefix+'-(\d+\.\d+\.\d+\.0)-x64\.'+$extension+'$')) { throw 'Unexpected package name' }
    $version = [version]$Matches[1]
    $archive = [IO.Compression.ZipFile]::OpenRead($Package)
    $outer = $null
    try {
        if ($Widget) {
            $outer = $archive
            $entries = @($outer.Entries)
            if ($entries.Count -ne 1 -or $entries[0].FullName -cne "BatteryHubWidget_${version}_x64.msix" -or
                $entries[0].Length -gt 64MB) { throw 'Unexpected Store upload contents' }
            $archive = [IO.Compression.ZipArchive]::new($entries[0].Open(), 'Read')
        }
        $xml = [xml]::new()
        $xml.XmlResolver = $null
        $stream = $archive.GetEntry('AppxManifest.xml').Open()
        try { $xml.Load($stream) } finally { $stream.Dispose() }
        $identity = $xml.Package.Identity
        if ($identity.Name -cne $identityName -or
            $identity.Publisher -cne 'CN=58B631CD-0857-48C6-8421-18B89975C5C3' -or
            $identity.ProcessorArchitecture -ne 'x64' -or $identity.Version -ne $version.ToString()) {
            throw 'Wrong package identity, architecture or version'
        }
        Assert-StoreManifest $xml -ForWidget:$Widget
        if ($Widget) {
            $apps = @($xml.Package.Applications.Application)
            $executables = @($archive.Entries | Where-Object Name -like '*.exe')
            if ($apps.Count -ne 1 -or $apps[0].Id -cne 'Widget' -or
                $executables.Count -ne 1 -or $executables[0].FullName -cne 'BatteryHubWidget.exe' -or
                !$archive.GetEntry('BatteryHubWidget.v2') -or !$archive.GetEntry('System.Runtime.dll') -or
                $xml.SelectSingleNode("//*[local-name()='StartupTask' or local-name()='Capability']") -or
                !$xml.SelectSingleNode("//*[local-name()='AppExtension' and @Id='Batteries' and @Name='microsoft.gameBarUIExtension']") -or
                !$xml.SelectSingleNode("//*[local-name()='AppExtension' and @Id='Strip' and @Name='microsoft.gameBarUIExtension']")) {
                throw 'Wrong widget payload'
            }
        }
    } finally {
        $archive.Dispose()
        if ($outer) { $outer.Dispose() }
    }
}

$tenant = [guid]::Parse($env:STORE_TENANT_ID)
$client = [guid]::Parse($env:STORE_CLIENT_ID)
$base = 'https://manage.devcenter.microsoft.com'
$app = "$base/v1.0/my/applications/$productId"
if (!$env:ACTIONS_ID_TOKEN_REQUEST_TOKEN -or !$env:ACTIONS_ID_TOKEN_REQUEST_URL) {
    throw 'GitHub OIDC unavailable. Check id-token: write in the protected Store job.'
}
$endpoint = [uri]$env:ACTIONS_ID_TOKEN_REQUEST_URL
if ($endpoint.Scheme -ne 'https' -or $endpoint.Host -notlike '*.actions.githubusercontent.com') {
    throw 'Unexpected GitHub OIDC endpoint'
}
$separator = if ($endpoint.Query) { '&' } else { '?' }
$audience = [uri]::EscapeDataString('api://AzureADTokenExchange')
try {
    $oidc = Invoke-RestMethod -Method Get -Uri "$endpoint${separator}audience=$audience" -Headers @{
        Authorization = "Bearer $env:ACTIONS_ID_TOKEN_REQUEST_TOKEN"
    } -MaximumRedirection 0
} catch { throw 'GitHub OIDC token request failed' }
if (!$oidc.value) { throw 'Missing GitHub OIDC token' }
try {
    $auth = Invoke-RestMethod -Method Post -Uri "https://login.microsoftonline.com/$tenant/oauth2/v2.0/token" -Body @{
        grant_type = 'client_credentials'
        scope = "$base/.default"
        client_id = $client.ToString()
        client_assertion_type = 'urn:ietf:params:oauth:client-assertion-type:jwt-bearer'
        client_assertion = $oidc.value
    } -MaximumRedirection 0
} catch {
    $code = [regex]::Match([string]$_.ErrorDetails.Message, 'AADSTS\d+').Value
    throw "Microsoft Entra OIDC exchange failed $code"
} finally { $oidc = $null }
if (!$auth.access_token) { throw 'Missing access token' }
Write-Host 'GitHub OIDC exchange with Microsoft Entra succeeded.'
function Invoke-StoreApi([string]$Method, [string]$Path, $Payload) {
    if ($readOnly -and $Method -ne 'GET') { throw 'Read-only Store check cannot submit changes' }
    $params = @{
        Method = $Method
        Uri = "$app$Path"
        Headers = @{Authorization = "Bearer $($auth.access_token)"}
        ContentType = 'application/json; charset=utf-8'
        MaximumRedirection = 0
    }
    if ($Payload) { $params.Body = ($Payload | ConvertTo-Json -Depth 100 -Compress -WarningAction Stop) }
    for ($attempt=1; $attempt -le 3; $attempt++) {
        try { return Invoke-RestMethod @params } catch {
            $statusCode = [int]$_.Exception.Response.StatusCode
            $transient = $statusCode -in 408,429,500,502,503,504 -or
                (!$statusCode -and ($_.Exception -is [Net.Http.HttpRequestException] -or
                    $_.Exception -is [OperationCanceledException]))
            if ($Method -ne 'GET' -or !$transient -or $attempt -eq 3) {
                throw "Partner Center $Method $Path failed (HTTP $statusCode). Check the existing submission before retrying."
            }
            $delay = [Math]::Max([double](2*$attempt), [double]$_.Exception.Response.Headers.RetryAfter.Delta.TotalSeconds)
            if ($delay -gt 60) { throw "Partner Center GET throttled (HTTP $statusCode). Try again later." }
            Write-Warning "Transient Store read failure (HTTP $statusCode). Retrying GET, attempt $($attempt+1)/3."
            Start-Sleep -Seconds $delay
        }
    }
}
function Get-CurrentVersion($submission) {
    $packages = @($submission.applicationPackages)
    if ($packages.Count -ne 1 -or $packages[0].architecture -ne 'x64' -or
        ($packages[0].fileName -notlike '*.msix' -and !($Widget -and $packages[0].fileName -like '*.msixupload')) -or $packages[0].fileStatus -ne 'Uploaded') {
        throw 'Expected one published x64 MSIX. Inspect Partner Center.'
    }
    $v = [version]::Parse($packages[0].version)
    return [version]::new($v.Major, $v.Minor, $v.Build, 0)
}
if ($VerifyOnly) { Invoke-StoreAudit; return }
$product = Invoke-StoreApi GET ''
if ($product.id -ne $productId) { throw 'Unexpected Store product' }
$published = $product.lastPublishedApplicationSubmission.id
if ($CheckOnly) {
    Write-Host "Read $productId successfully. Published: $([bool]$published). Pending submission: $([bool]$product.pendingApplicationSubmission)."
    if ($Widget -and $product.pendingApplicationSubmission) {
        $pending = $product.pendingApplicationSubmission.id
        if ($pending -notmatch '^[0-9]+$') { throw 'Invalid pending widget submission ID' }
        for ($scan=1; $scan -le 3; $scan++) {
            $review = Invoke-StoreApi GET "/submissions/$pending"
            $progress = Invoke-StoreApi GET "/submissions/$pending/status"
            # Public CI logs must not include certification reports, reviewer notes or signed URLs.
            $states = 'None','Canceled','PendingCommit','CommitStarted','CommitFailed','PendingPublication',
                'Publishing','Published','PublishFailed','PreProcessing','PreProcessingFailed',
                'Certification','CertificationFailed','Release','ReleaseFailed'
            if ($review.id -ne $pending -or $review.status -notin $states -or $progress.status -notin $states) {
                throw 'Invalid widget submission response'
            }
            Write-Host "Widget submission status: $($progress.status)"
            if ($progress.status -ne $review.status) {
                Write-Warning "Submission details report $($review.status). Check Partner Center before acting."
            }
            Test-StoreStatus $progress
            Test-StoreStatus $review
            if ($review.targetPublishMode -ne 'Manual') { throw 'Widget publication is not on manual hold' }
            Write-Host 'Widget publication mode: Manual'
            if ($progress.status -in 'PreProcessing','Certification','PendingPublication') {
                $snapshot = Get-StoreSnapshot $review
                try { Assert-WidgetBaseline $snapshot }
                catch {
                    if ($scan -ge 3 -or $progress.status -ne 'PreProcessing' -or $review.status -ne 'PreProcessing') { throw }
                    Write-Warning 'Widget listing still processing. Rechecking before reporting incomplete metadata.'
                    Start-Sleep -Seconds (3*$scan)
                    continue
                }
                Write-Host "Widget listings verified: $($snapshot.listings.Count)"
            }
            break
        }
    }
    if ($Widget -and $published -match '^\d+$') {
        $live = Invoke-StoreApi GET "/submissions/$published"
        if ($live.id -ne $published) { throw 'Unexpected published widget submission' }
        $snapshot = Get-StoreSnapshot $live
        Assert-WidgetBaseline $snapshot
        Write-Host "Published widget listings verified: $($snapshot.listings.Count)"
    }
    if ($env:STORE_CHECK_ARCHIVE -eq 'yes' -and $published -match '^\d+$') {
        $live = Invoke-StoreApi GET "/submissions/$published"
        if ($live.id -ne $published) { throw 'Unexpected published submission' }
        $projection = Get-StoreSnapshot $live
        Save-StoreSnapshot $projection $published baseline (Get-CurrentVersion $live)
        Write-Host "Published listings: $($projection.listings.Count); trailers: $($projection.trailers.Count)"
        Assert-StoreBaseline $projection
        if ($product.pendingApplicationSubmission) {
            $pending = $product.pendingApplicationSubmission.id
            if ($pending -notmatch '^[0-9]+$') { throw 'Invalid pending submission ID' }
            $review = Invoke-StoreApi GET "/submissions/$pending"
            if ($review.id -ne $pending) { throw 'Unexpected pending submission' }
            Test-StoreStatus $review
            Write-Host "Pending submission $pending, status $($review.status)"
            foreach ($entry in $review.applicationPackages) {
                if ($entry.fileName -match '^BatteryHub-[0-9.]+-x64\.msix$') {
                    Write-Host "Package $($entry.fileName) $($entry.fileStatus)"
                }
            }
            $snapshot = Get-StoreSnapshot $review
            foreach ($p in @($projection.pricing, $snapshot.pricing)) {
                Write-Host "Pricing tier $($p.priceId), advanced $($p.isAdvancedPricingModel), markets $($p.marketSpecificPricings.Count)"
            }
            $diff = @(Compare-StoreFields $projection $snapshot | Where-Object { $_ -notmatch '^store\.listings\.[\w-]+\.baseListing\.releaseNotes$' })
            Write-Host "Non-note differences ($($diff.Count)): $(($diff | Select-Object -First 10) -join ', ')"
        }
    }
    return
}
if (!$published) { throw 'Publish the first submission in Partner Center before updating' }
if ($ResumeDraft) {
    if ($Widget -or $product.pendingApplicationSubmission.id -cne $ResumeDraft -or $ResumeDraft -eq $published) {
        throw 'Unexpected pending Store submission. No changes made.'
    }
} elseif ($product.pendingApplicationSubmission) { throw 'Pending Store submission exists. No changes made.' }
if ($published -notmatch '^\d+$') { throw 'Invalid published submission ID' }
$live = Invoke-StoreApi GET "/submissions/$published"
if ($live.id -ne $published) { throw 'Unexpected published submission' }
$current = Get-CurrentVersion $live
if ($version -le $current) { Write-Host "Store already has $current or later"; return }
$baseline = Get-StoreSnapshot $live
if ($Widget) {
    Assert-WidgetBaseline $baseline
} else {
    Assert-StoreBaseline $baseline
    $tag = 'V'+$version.ToString(3)
    $languages = @($baseline.listings.Keys | ForEach-Object { $_.ToLowerInvariant() })
    $raw = & node "$PSScriptRoot/store-notes.mjs" $tag @languages
    if ($LASTEXITCODE) { throw "Cannot generate complete notes for $tag" }
    $notes = $raw | ConvertFrom-Json -AsHashtable
    if ($notes.Count -ne $languages.Count) { throw 'Incomplete Store notes' }
    Save-StoreSnapshot $baseline $published before $current
}
$zip = Join-Path ([IO.Path]::GetTempPath()) ("batteryhub-" + [guid]::NewGuid() + ".zip")
try {
    $payload = [IO.Compression.ZipFile]::Open($zip, 'Create')
    try {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($payload, $Package, $name)
    } finally { $payload.Dispose() }
    if ($ResumeDraft) {
        $draft = Invoke-StoreApi GET "/submissions/$ResumeDraft"
        if ($draft.id -cne $ResumeDraft -or $draft.status -cne 'PendingCommit' -or $draft.statusDetails.errors) {
            throw 'Unexpected draft state. No changes made.'
        }
    } else {
        $draft = Invoke-StoreApi POST '/submissions'
        if ($draft.id -notmatch '^\d+$' -or $draft.id -eq $published -or (Get-CurrentVersion $draft) -ne $current) {
            throw 'Unexpected draft. Inspect Partner Center.'
        }
        Assert-StoreMatch $baseline $draft 'cloned draft'
    }
    if ($draft.notesForCertification -cne $live.notesForCertification) { throw 'Changed certification notes' }
    $expected = Get-StoreSnapshot $live
    if ($Widget) {
        # The widget has an independent version and no desktop release notes.
        $expected.targetPublishMode = 'Manual'
        $draft.targetPublishMode = 'Manual'
    } else {
        foreach ($language in $expected.listings.Keys) {
            $note = $notes[$language.ToLowerInvariant()]
            if ([string]::IsNullOrWhiteSpace($note)) { throw "Missing notes for $language" }
            $expected.listings[$language].baseListing.releaseNotes = $note
            if (!$ResumeDraft) {
                $draft.listings.$language.baseListing | Add-Member -Force -NotePropertyName releaseNotes -NotePropertyValue $note
            }
        }
    }
    $path = "/submissions/$($draft.id)"
    $upload = [uri]$draft.fileUploadUrl
    if ($upload.Scheme -ne 'https' -or !$upload.Host.EndsWith('.blob.core.windows.net')) {
        throw 'Unexpected upload destination'
    }
    $oldFile = $live.applicationPackages[0].fileName
    if ($ResumeDraft) {
        Assert-StorePackages $draft $oldFile $name
        Assert-StoreMatch $expected $draft 'saved draft'
        Assert-UploadedPackage $upload $Package
    } else {
        $draft.applicationPackages[0].fileStatus = 'PendingDelete'
        $draft.applicationPackages = @($draft.applicationPackages) + @(@{fileName=$name;fileStatus='PendingUpload'})
        Assert-StorePackages $draft $oldFile $name
        Assert-StoreMatch $expected $draft 'outgoing draft'
        $null = Invoke-StoreApi PUT $path $draft
        try {
            $null = Invoke-RestMethod -Method Put -Uri $upload -Headers @{'x-ms-blob-type'='BlockBlob'} -InFile $zip -ContentType 'application/zip' -MaximumRedirection 0
        } catch { throw 'MSIX upload failed. Inspect the uncommitted draft.' }
    }
    $saved = Invoke-StoreApi GET $path
    if ($ResumeDraft -and $saved.status -cne 'PendingCommit') { throw 'Draft state changed before commit' }
    if ($saved.id -ne $draft.id -or $saved.statusDetails.errors -or
        $saved.notesForCertification -cne $live.notesForCertification) { throw 'Invalid Store draft readback' }
    Assert-StoreMatch $expected $saved 'saved draft'
    Assert-StorePackages $saved $oldFile $name
    if (!$Widget) {
        Save-StoreSnapshot $expected $draft.id expected $version
        Add-StoreAudit $expected $draft.id $version
    }
    $null = Invoke-StoreApi POST "$path/commit"
    $result = Invoke-StoreApi GET "$path/status"
    Test-StoreStatus $result
    Write-Host "Submitted MSIX $version for certification. Submission $($draft.id), status $($result.status)."
} finally {
    if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip }
}
