# Offline contract test. All HTTP calls are intercepted in this scope.
param([Parameter(Mandatory)][string]$Package)
$ErrorActionPreference = 'Stop'
$old = $env:STORE_TENANT_ID, $env:STORE_CLIENT_ID, $env:ACTIONS_ID_TOKEN_REQUEST_URL, $env:ACTIONS_ID_TOKEN_REQUEST_TOKEN
try {
    $env:STORE_TENANT_ID = [guid]::NewGuid()
    $env:STORE_CLIENT_ID = [guid]::NewGuid()
    $env:ACTIONS_ID_TOKEN_REQUEST_URL = 'https://test.actions.githubusercontent.com/oidc?api-version=2.0'
    $env:ACTIONS_ID_TOKEN_REQUEST_TOKEN = 'test-only'
    $file = Get-Item -LiteralPath $Package
    $expected = $file.Name
    function Invoke-RestMethod($Method,$Uri,$Body,$Headers,$InFile,$ContentType,$MaximumRedirection) {
        $calls.Add("$Method $([uri]::new($Uri).AbsolutePath)")
        if ($MaximumRedirection -ne 0) { throw 'Unexpected redirect policy' }
        if ($Uri -like 'https://test.actions.githubusercontent.com/*') {
            if ($Method -ne 'GET' -or $Headers.Authorization -cne 'Bearer test-only' -or
                $Uri -cne "$env:ACTIONS_ID_TOKEN_REQUEST_URL&audience=api%3A%2F%2FAzureADTokenExchange") {
                throw 'Invalid GitHub token request'
            }
            if ($case -eq 'noAssertion') { return @{} }
            return @{value='test-assertion'}
        }
        if ($Uri -eq "https://login.microsoftonline.com/$env:STORE_TENANT_ID/oauth2/v2.0/token") {
            if ($Method -ne 'POST' -or $Headers.Authorization -or $Body.ContainsKey('client_secret') -or
                $Body.client_assertion -cne 'test-assertion' -or $Body.client_id -ne $env:STORE_CLIENT_ID -or
                $Body.client_assertion_type -cne 'urn:ietf:params:oauth:client-assertion-type:jwt-bearer' -or
                $Body.grant_type -cne 'client_credentials' -or $Body.scope -cne 'https://manage.devcenter.microsoft.com/.default') {
                throw 'Invalid Entra exchange'
            }
            if ($case -eq 'denied') { throw 'Simulated Entra rejection' }
            return @{access_token='fake'}
        }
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
        if ($Headers.Authorization -cne 'Bearer fake') { throw 'Wrong Store authorization' }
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
    foreach ($case in 'missing','noAssertion','denied','check','wrongProduct') {
        $calls = [Collections.Generic.List[string]]::new()
        $errorText = ''
        $env:ACTIONS_ID_TOKEN_REQUEST_TOKEN = if ($case -eq 'missing') { $null } else { 'test-only' }
        try { & "$PSScriptRoot/store-submit.ps1" -CheckOnly } catch { $errorText = $_.Exception.Message }
        $expectedCalls = @{missing=0;noAssertion=1;denied=2;check=3;wrongProduct=3}[$case]
        $pattern = @{missing='GitHub OIDC unavailable';noAssertion='Missing GitHub OIDC token';denied='Entra OIDC exchange failed';check='^$';wrongProduct='Unexpected Store product'}[$case]
        if ($calls.Count -ne $expectedCalls -or $errorText -notmatch $pattern -or
            ($calls.Count -ge 1 -and $calls[0] -ne 'Get /oidc') -or
            ($calls.Count -ge 2 -and $calls[1] -notmatch '^Post /[^/]+/oauth2/v2.0/token$') -or
            ($calls.Count -eq 3 -and $calls[2] -cne 'GET /v1.0/my/applications/9NZNK4HHV1Z3')) {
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
    $env:STORE_TENANT_ID, $env:STORE_CLIENT_ID, $env:ACTIONS_ID_TOKEN_REQUEST_URL, $env:ACTIONS_ID_TOKEN_REQUEST_TOKEN = $old
}
