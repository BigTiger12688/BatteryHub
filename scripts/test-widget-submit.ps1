# Offline only. The nested store script sees this local HTTP mock.
param([Parameter(Mandatory)][string]$Package)
$ErrorActionPreference = 'Stop'
$vars = @{}
foreach ($key in 'GITHUB_STEP_SUMMARY','STORE_CHECK_ARCHIVE','STORE_TENANT_ID','STORE_CLIENT_ID','ACTIONS_ID_TOKEN_REQUEST_URL','ACTIONS_ID_TOKEN_REQUEST_TOKEN') {
    $vars[$key] = [Environment]::GetEnvironmentVariable($key)
}
try {
    $env:GITHUB_STEP_SUMMARY = ''
    $env:STORE_CHECK_ARCHIVE = ''
    $env:STORE_TENANT_ID = [guid]::NewGuid()
    $env:STORE_CLIENT_ID = [guid]::NewGuid()
    $env:ACTIONS_ID_TOKEN_REQUEST_URL = 'https://test.actions.githubusercontent.com/oidc'
    $env:ACTIONS_ID_TOKEN_REQUEST_TOKEN = 'test-only'
    $expectedFile = (Get-Item $Package).Name
    # Independent fixture from the first widget submission, not the package generator.
    $locales = 'en-us zh-cn zh-tw ja de fr es ko pt-br ru it-it ar cs fa he hu id nl pl ro sv th tr uk uz-latn-uz vi'.Split(' ')
    . "$PSScriptRoot/store-guard.ps1"
    Assert-WidgetLanguages -Manifest -Languages $locales
    foreach ($replacement in 'uz','zh-TW','fi') {
        $failure = ''
        try { Assert-WidgetLanguages -Manifest -Languages ($locales -replace '^uz-latn-uz$', $replacement) }
        catch { $failure = $_.Exception.Message }
        if ($failure -notmatch 'Invalid widget languages') { throw "Accepted invalid package locale $replacement" }
    }
    function New-WidgetListings {
        $listings = @{}
        foreach ($locale in $locales) {
            $listings[$locale] = @{baseListing=@{
                title='BatteryHub Game Bar Widget';description='Widget description';shortDescription='Short';releaseNotes='original'
                keywords=@('battery','charge','wireless','overlay');features=@('Independent strip')
                images=@(@{imageType='Screenshot';fileStatus='Uploaded';id='hud'},
                         @{imageType='Screenshot';fileStatus='Uploaded';id='strip'})
            }}
        }
        $listings.ja.baseListing.title=$null
        $listings.de.baseListing.Remove('title')
        switch ($case) {
            'missingDefault' { $listings['en-us'].baseListing.title=$null }
            'readRecover' { if (!$delays.Count) { $listings.ja.baseListing.shortDescription='' } }
            'readIncomplete' { $listings.ja.baseListing.shortDescription='' }
            'missingLocale' { $listings.Remove('zh-tw') }
            'duplicateLocale' { $listings.uz = $listings['uz-latn-uz'] }
            'wrongLocale' { $listings.fi = $listings['zh-cn']; $listings.Remove('zh-cn') }
            'short' { $listings.ja.baseListing.shortDescription = '' }
            'missingShot' { $listings.id.baseListing.images = @($listings.id.baseListing.images[0]) }
            'duplicateShot' { $listings.uk.baseListing.images[1].id = 'hud' }
            'pendingShot' { $listings.ko.baseListing.images[0].fileStatus = 'PendingUpload' }
            'update' { $listings.uz = $listings['uz-latn-uz']; $listings.Remove('uz-latn-uz') }
        }
        return $listings
    }
    function Invoke-RestMethod($Method,$Uri,$Body,$Headers,$InFile,$ContentType,$MaximumRedirection) {
        if ($MaximumRedirection -ne 0) { throw 'redirect' }
        if ($Uri -like 'https://test.actions.githubusercontent.com/*') { return @{value='fixture'} }
        if ($Uri -like 'https://login.microsoftonline.com/*') { return @{access_token='fixture'} }
        if ($case -like 'read*' -and $Method -ne 'GET') { throw 'write during read-only check' }
        if ($Uri -eq 'https://mock.blob.core.windows.net/upload') {
            if ($Headers.Authorization) { throw 'authorization leak' }
            $zipFile = [IO.Compression.ZipFile]::OpenRead($InFile)
            try {
                if ($zipFile.Entries.Count -ne 1 -or !$zipFile.GetEntry($expectedFile)) { throw 'wrong upload' }
            } finally { $zipFile.Dispose() }
            $testState.uploaded = $true
            return
        }
        $rootUri = 'https://manage.devcenter.microsoft.com/v1.0/my/applications/9PH2K2WKGSBD'
        if ($Uri -eq $rootUri) {
            $record = @{id='9PH2K2WKGSBD'}
            if ($case -ne 'first') { $record.lastPublishedApplicationSubmission=@{id='12'} }
            if ($case -eq 'pending' -or $case -like 'read*') { $record.pendingApplicationSubmission=@{id='13'} }
            if ($case -eq 'readInvalidId') { $record.pendingApplicationSubmission.id='13/commit' }
            return $record
        }
        if (!$Uri.StartsWith("$rootUri/")) { throw 'unexpected product' }
        $endpointPath = $Uri.Substring($rootUri.Length)
        if ($endpointPath -in '/submissions','/submissions/12') {
            if ($Method -eq 'POST') { $testState.draft = $true }
            $revision = if ($case -eq 'same') { $expectedFile.Split('-')[1] } else { '1.0.0.0' }
            return (@{
                id = $(if ($Method -eq 'POST') {'13'} else {'12'})
                fileUploadUrl='https://mock.blob.core.windows.net/upload'
                applicationPackages=@(@{fileName='old.msixupload';architecture='x64';version=$revision;fileStatus='Uploaded'})
                pricing=@{priceId='Free';isAdvancedPricingModel=$true};visibility='Public';targetPublishMode='Immediate'
                listings=New-WidgetListings
            } | ConvertTo-Json -Depth 20 | ConvertFrom-Json)
        }
        if ($endpointPath -eq '/submissions/13') {
            if ($case -like 'read*') {
                return (@{
                    id='13';status=$status;targetPublishMode=$(if ($case -eq 'readImmediate') {'Immediate'} else {'Manual'})
                    notesForCertification='private-notes';statusDetails=@{certificationReports=@('private-report')}
                    pricing=@{priceId='Free';isAdvancedPricingModel=$true};visibility='Public';listings=New-WidgetListings
                } | ConvertTo-Json -Depth 20 | ConvertFrom-Json)
            }
            if ($Method -eq 'PUT') {
                $testState.saved = $Body | ConvertFrom-Json
                return
            }
            if ($case -eq 'lostHold') { $testState.saved.targetPublishMode = 'Immediate' }
            $testState.saved.pricing.isAdvancedPricingModel=$false
            if ($case -eq 'changed') { $testState.saved.listings.'en-us'.baseListing.title = 'changed' }
            if ($case -eq 'lostShot') { $testState.saved.listings.ar.baseListing.images = @() }
            return $testState.saved
        }
        if ($endpointPath -eq '/submissions/13/commit') {
            $testState.commit = $true
            if (!$testState.uploaded -or $testState.saved.targetPublishMode -ne 'Manual' -or
                $testState.saved.listings.'en-us'.baseListing.releaseNotes -ne 'original' -or
                !$testState.saved.listings.uz) { throw 'unsafe submission' }
            return
        }
        if ($endpointPath -eq '/submissions/13/status') {
            if ($case -eq 'readDisagree') { return @{status='CertificationFailed'} }
            if ($case -like 'read*') { return @{status=$status} }
            return @{status='CommitStarted'}
        }
        throw 'unexpected request'
    }
    function Start-Sleep($Seconds) { $delays.Add($Seconds) }
    $delays=[Collections.Generic.List[int]]::new()
    $checks = @{
        readRecover='PreProcessing';readIncomplete='PreProcessing'
        readProcessing='PreProcessing';readDisagree='PreProcessing'
        readReview='Certification';readHold='PendingPublication';readFailed='CertificationFailed'
        readImmediate='Certification';readInvalidId='Certification';readUnknown='private-report'
    }
    foreach ($case in $checks.Keys) {
        $delays.Clear()
        $status = $checks[$case]
        $failure = $result = ''
        try { $result = (& "$PSScriptRoot/store-submit.ps1" -Widget -CheckOnly 6>&1 3>&1 | Out-String) }
        catch { $failure = $_.Exception.Message }
        $expected = @{readIncomplete='ja.shortDescription';readFailed='CertificationFailed';readDisagree='CertificationFailed';readImmediate='not on manual hold'
            readInvalidId='Invalid pending';readUnknown='Invalid widget submission response'}
        if ($delays.Count -ne [int]@{readRecover=1;readIncomplete=2}[$case]) { throw "Unexpected widget retry $case" }
        if ($expected.ContainsKey($case)) {
            if ($failure -notmatch $expected[$case]) { throw "Unexpected result for ${case}: $failure" }
        } elseif ($failure -or $result -notmatch "status: $status" -or $result -notmatch 'listings verified: 26') {
            throw "Missing read-only status for ${case}: $failure"
        }
        if ("$result $failure" -match 'private-') { throw 'Private review material in output' }
    }
    $match = @{
        missingDefault='en-us.title'
        first='Publish the first';pending='Pending Store';same='^$';changed='Unexpected Store changes'
        lostHold='Unexpected Store changes';lostShot='Unexpected Store changes';update='^$'
        missingLocale='Invalid widget languages';duplicateLocale='Invalid widget languages'
        wrongLocale='Invalid widget languages';short='Incomplete widget content'
        missingShot='Missing widget screenshot';duplicateShot='Missing widget screenshot';pendingShot='Invalid widget screenshot'
    }
    foreach ($case in $match.Keys) {
        $testState = @{}
        $failure = ''
        try { & "$PSScriptRoot/store-submit.ps1" -Widget -Package $Package }
        catch { $failure = $_.Exception.Message }
        if ($failure -notmatch $match[$case] -or [bool]$testState.commit -ne ($case -eq 'update') -or
            [bool]$testState.draft -ne ($case -in 'changed','lostHold','lostShot','update')) { throw "Offline widget test failed ($case): $failure" }
    }
    Write-Host 'All widget submission simulations passed'
} finally {
    foreach ($key in $vars.Keys) { [Environment]::SetEnvironmentVariable($key,$vars[$key]) }
}
