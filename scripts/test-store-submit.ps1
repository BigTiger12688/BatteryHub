# Offline contract test. All HTTP calls are intercepted in this scope.
param([Parameter(Mandatory)][string]$Package)
$ErrorActionPreference = 'Stop'
$old = $env:STORE_TENANT_ID, $env:STORE_CLIENT_ID, $env:STORE_CLIENT_SECRET
try {
    $env:STORE_TENANT_ID = [guid]::NewGuid()
    $env:STORE_CLIENT_ID = [guid]::NewGuid()
    $env:STORE_CLIENT_SECRET = 'test-only'
    $file = Get-Item -LiteralPath $Package
    $expected = $file.Name
    function Invoke-RestMethod($Method,$Uri,$Body,$Headers,$InFile,$ContentType,$MaximumRedirection) {
        $calls.Add("$Method $([uri]::new($Uri).AbsolutePath)")
        if ($Uri -like 'https://login.microsoftonline.com/*') { return @{access_token='fake'} }
        if ($Uri -like 'https://test.blob.core.windows.net/*') {
            if ($Headers.Authorization) { throw 'Token sent to blob storage' }
            $content = [IO.Compression.ZipFile]::OpenRead($InFile)
            try {
                if ($content.Entries.Count -ne 1 -or $content.GetEntry($expected).Length -ne $file.Length) {
                    throw 'Incorrect package uploaded'
                }
            } finally { $content.Dispose() }
            if ($case -eq 'upload') { throw 'Simulated upload failure' }
            return
        }
        if ($Uri -notlike 'https://manage.devcenter.microsoft.com/v1.0/my/applications/9NZNK4HHV1Z3*') { throw 'Unexpected target' }
        if ($Uri -like '*/9NZNK4HHV1Z3') {
            if ($case -eq 'check') { return @{id='9NZNK4HHV1Z3';pendingApplicationSubmission=@{id='234'}} }
            if ($case -eq 'wrongProduct') { return @{id='unexpected'} }
            if ($case -eq 'first') { return @{} }
            return @{lastPublishedApplicationSubmission=@{id='123'};pendingApplicationSubmission=($case -eq 'pending')}
        }
        if ($Uri -like '*/submissions/123' -or $Uri -like '*/submissions') {
            $prior = if ($case -eq 'already') { $expected.Split('-')[1] } else { '0.9.9.0' }
            return @{id='234'; listings=@{'en-us'='keep'};fileUploadUrl='https://test.blob.core.windows.net/fake'
                applicationPackages=@(@{fileName='old.msix';architecture='X64';version=$prior;fileStatus='Uploaded'})}
        }
        if ($Method -eq 'PUT' -and $Uri -like '*/submissions/234') {
            $data = $Body | ConvertFrom-Json
            if ($data.applicationPackages[0].fileStatus -ne 'PendingDelete' -or
                $data.applicationPackages[1].fileName -ne $expected -or
                $data.applicationPackages[1].fileStatus -ne 'PendingUpload' -or
                $data.listings.'en-us' -ne 'keep') { throw 'Draft modified incorrectly' }
            return
        }
        if ($Uri -like '*/234/commit') { return }
        if ($Uri -like '*/234/status') { return @{status='CommitStarted'} }
        throw 'Unexpected API call'
    }
    foreach ($case in 'check','wrongProduct') {
        $calls = [Collections.Generic.List[string]]::new()
        $errorText = ''
        try { & "$PSScriptRoot/store-submit.ps1" -CheckOnly } catch { $errorText = $_.Exception.Message }
        if ($calls.Count -ne 2 -or $calls[0] -notmatch '^Post /[^/]+/oauth2/token$' -or
            $calls[1] -cne 'GET /v1.0/my/applications/9NZNK4HHV1Z3' -or
            ($case -eq 'check' -and $errorText) -or
            ($case -eq 'wrongProduct' -and $errorText -ne 'Unexpected Store product')) {
            throw "Unexpected $case outcome $errorText ($calls)"
        }
        Write-Host "PASS $case"
    }
    foreach ($case in 'first','pending','already','upload','update') {
        $calls = [Collections.Generic.List[string]]::new()
        $errorText = ''
        try { & "$PSScriptRoot/store-submit.ps1" -Package $file.FullName } catch { $errorText = $_.Exception.Message }
        $pattern = @{first='Publish the first';pending='Pending Store';already='^$';upload='upload failed';update='^$'}[$case]
        if ($errorText -notmatch $pattern -or
            [bool]($calls -match '/commit$') -ne ($case -eq 'update') -or
            [bool]($calls -match '/submissions$') -ne ($case -in 'upload','update')) {
            throw "Unexpected $case outcome $errorText ($calls)"
        }
        Write-Host "PASS $case"
    }
} finally {
    $env:STORE_TENANT_ID, $env:STORE_CLIENT_ID, $env:STORE_CLIENT_SECRET = $old
}
