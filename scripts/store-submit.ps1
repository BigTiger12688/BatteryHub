# Run on the protected main branch. Never execute code from the uploaded package.
[CmdletBinding(DefaultParameterSetName='Publish')]
param(
    [Parameter(Mandatory,ParameterSetName='Publish')][string]$Package,
    [Parameter(Mandatory,ParameterSetName='Check')][switch]$CheckOnly
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$readOnly = $PSCmdlet.ParameterSetName -eq 'Check'
if (!$readOnly) {
    $Package = (Get-Item -LiteralPath $Package).FullName
    $name = [IO.Path]::GetFileName($Package)
    if ($name -cnotmatch '^BatteryHub-(\d+\.\d+\.\d+\.0)-x64\.msix$') { throw 'Unexpected package name' }
    $version = [version]$Matches[1]
    $archive = [IO.Compression.ZipFile]::OpenRead($Package)
    try {
        $xml = [xml]::new()
        $xml.XmlResolver = $null
        $stream = $archive.GetEntry('AppxManifest.xml').Open()
        try { $xml.Load($stream) } finally { $stream.Dispose() }
        $identity = $xml.Package.Identity
        if ($identity.Name -cne 'BigTiger.BatteryHubbyBigTiger' -or
            $identity.Publisher -cne 'CN=58B631CD-0857-48C6-8421-18B89975C5C3' -or
            $identity.ProcessorArchitecture -ne 'x64' -or $identity.Version -ne $version.ToString()) {
            throw 'Wrong package identity, architecture or version'
        }
    } finally { $archive.Dispose() }
}

$tenant = [guid]::Parse($env:STORE_TENANT_ID)
$client = [guid]::Parse($env:STORE_CLIENT_ID)
$base = 'https://manage.devcenter.microsoft.com'
$app = "$base/v1.0/my/applications/9NZNK4HHV1Z3"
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
    try { Invoke-RestMethod @params } catch {
        $statusCode = [int]$_.Exception.Response.StatusCode
        throw "Partner Center $Method $Path failed (HTTP $statusCode). Check the existing submission before retrying."
    }
}
$product = Invoke-StoreApi GET ''
if ($readOnly) {
    if ($product.id -ne '9NZNK4HHV1Z3') { throw 'Unexpected Store product' }
    Write-Host "Read BatteryHub successfully. Published: $([bool]$product.lastPublishedApplicationSubmission.id). Pending submission: $([bool]$product.pendingApplicationSubmission)."
    return
}
if (!$product.lastPublishedApplicationSubmission.id) { throw 'Publish the first submission in Partner Center before updating' }
if ($product.pendingApplicationSubmission) { throw 'Pending Store submission exists. No changes made.' }
$published = $product.lastPublishedApplicationSubmission.id
if ($published -notmatch '^\d+$') { throw 'Invalid published submission ID' }
function Get-CurrentVersion($submission) {
    $packages = @($submission.applicationPackages)
    if ($packages.Count -ne 1 -or $packages[0].architecture -ne 'x64' -or
        $packages[0].fileName -notlike '*.msix' -or $packages[0].fileStatus -ne 'Uploaded') {
        throw 'Expected one published x64 MSIX. Inspect Partner Center.'
    }
    $v = [version]::Parse($packages[0].version)
    return [version]::new($v.Major, $v.Minor, $v.Build, 0)
}
$current = Get-CurrentVersion (Invoke-StoreApi GET "/submissions/$published")
if ($version -le $current) { Write-Host "Store already has $current or later"; return }
$zip = Join-Path ([IO.Path]::GetTempPath()) ("batteryhub-" + [guid]::NewGuid() + ".zip")
try {
    $payload = [IO.Compression.ZipFile]::Open($zip, 'Create')
    try {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($payload, $Package, $name)
    } finally { $payload.Dispose() }
    $draft = Invoke-StoreApi POST '/submissions'
    if ($draft.id -notmatch '^\d+$' -or (Get-CurrentVersion $draft) -ne $current) {
        throw 'Unexpected draft. Inspect Partner Center.'
    }
    $path = "/submissions/$($draft.id)"
    $upload = [uri]$draft.fileUploadUrl
    if ($upload.Scheme -ne 'https' -or !$upload.Host.EndsWith('.blob.core.windows.net')) {
        throw 'Unexpected upload destination'
    }
    $draft.applicationPackages[0].fileStatus = 'PendingDelete'
    $draft.applicationPackages = @($draft.applicationPackages) + @(@{fileName=$name;fileStatus='PendingUpload'})
    $null = Invoke-StoreApi PUT $path $draft
    try {
        $null = Invoke-RestMethod -Method Put -Uri $upload -Headers @{'x-ms-blob-type'='BlockBlob'} -InFile $zip -ContentType 'application/zip' -MaximumRedirection 0
    } catch { throw 'MSIX upload failed. Inspect the uncommitted draft.' }
    $null = Invoke-StoreApi POST "$path/commit"
    $result = Invoke-StoreApi GET "$path/status"
    if (!$result.status -or $result.status -match 'Failed|Canceled|Rejected' -or $result.statusDetails.errors) {
        throw 'Check the submission status and errors in Partner Center'
    }
    Write-Host "Submitted MSIX $version for certification. Submission $($draft.id), status $($result.status)."
} finally {
    if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip }
}
