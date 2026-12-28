# Offline only. The nested store script sees this local HTTP mock.
param([Parameter(Mandatory)][string]$Package)
$ErrorActionPreference = 'Stop'
$vars = @{}
foreach ($key in 'STORE_CHECK_ARCHIVE','STORE_TENANT_ID','STORE_CLIENT_ID','ACTIONS_ID_TOKEN_REQUEST_URL','ACTIONS_ID_TOKEN_REQUEST_TOKEN') {
    $vars[$key] = [Environment]::GetEnvironmentVariable($key)
}
try {
    $env:STORE_CHECK_ARCHIVE = ''
    $env:STORE_TENANT_ID = [guid]::NewGuid()
    $env:STORE_CLIENT_ID = [guid]::NewGuid()
    $env:ACTIONS_ID_TOKEN_REQUEST_URL = 'https://test.actions.githubusercontent.com/oidc'
    $env:ACTIONS_ID_TOKEN_REQUEST_TOKEN = 'test-only'
    $expectedFile = (Get-Item $Package).Name
    function Invoke-RestMethod($Method,$Uri,$Body,$Headers,$InFile,$ContentType,$MaximumRedirection) {
        if ($MaximumRedirection -ne 0) { throw 'redirect' }
        if ($Uri -like 'https://test.actions.githubusercontent.com/*') { return @{value='fixture'} }
        if ($Uri -like 'https://login.microsoftonline.com/*') { return @{access_token='fixture'} }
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
            if ($case -eq 'pending') { $record.pendingApplicationSubmission=@{id='13'} }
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
                pricing=@{priceId='Free'};visibility='Public';targetPublishMode='Immediate'
                listings=@{en=@{baseListing=@{title='Widget';description='Widget description';releaseNotes='original'
                    images=@(@{imageType='Screenshot';fileStatus='Uploaded';id='test'})}}}
            } | ConvertTo-Json -Depth 20 | ConvertFrom-Json)
        }
        if ($endpointPath -eq '/submissions/13') {
            if ($Method -eq 'PUT') {
                $testState.saved = $Body | ConvertFrom-Json
                return
            }
            if ($case -eq 'lostHold') { $testState.saved.targetPublishMode = 'Immediate' }
            if ($case -eq 'changed') { $testState.saved.listings.en.baseListing.title = 'changed' }
            return $testState.saved
        }
        if ($endpointPath -eq '/submissions/13/commit') {
            $testState.commit = $true
            if (!$testState.uploaded -or $testState.saved.targetPublishMode -ne 'Manual' -or
                $testState.saved.listings.en.baseListing.releaseNotes -ne 'original') { throw 'unsafe submission' }
            return
        }
        if ($endpointPath -eq '/submissions/13/status') { return @{status='CommitStarted'} }
        throw 'unexpected request'
    }
    foreach ($case in 'first','pending','same','changed','lostHold','update') {
        $testState = @{}
        $failure = ''
        try { & "$PSScriptRoot/store-submit.ps1" -Widget -Package $Package }
        catch { $failure = $_.Exception.Message }
        $match = @{first='Publish the first';pending='Pending Store';same='^$';changed='Unexpected Store changes';lostHold='Unexpected Store changes';update='^$'}
        if ($failure -notmatch $match[$case] -or [bool]$testState.commit -ne ($case -eq 'update') -or
            [bool]$testState.draft -ne ($case -in 'changed','lostHold','update')) { throw "Offline widget test failed ($case): $failure" }
    }
    Write-Host 'All widget submission simulations passed'
} finally {
    foreach ($key in $vars.Keys) { [Environment]::SetEnvironmentVariable($key,$vars[$key]) }
}
