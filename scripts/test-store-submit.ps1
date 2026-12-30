# Offline contract test. All HTTP calls are intercepted in this scope.
param([string]$Package)
$ErrorActionPreference = 'Stop'
$scratch = [IO.Directory]::CreateTempSubdirectory('batteryhub-test-')
$originalSummary = $env:GITHUB_STEP_SUMMARY
$env:GITHUB_STEP_SUMMARY = Join-Path $scratch.FullName 'summary.md'
$originalArchive = $env:STORE_CHECK_ARCHIVE
$env:STORE_CHECK_ARCHIVE = ''
$old = $env:STORE_TENANT_ID, $env:STORE_CLIENT_ID, $env:ACTIONS_ID_TOKEN_REQUEST_URL, $env:ACTIONS_ID_TOKEN_REQUEST_TOKEN
try {
    if (!$Package) {
        $Package = Join-Path $scratch.FullName 'BatteryHub-1.3.0.0-x64.msix'
        $archive = [IO.Compression.ZipFile]::Open($Package,'Create')
        $writer = [IO.StreamWriter]::new($archive.CreateEntry('AppxManifest.xml').Open())
        $locales = (Get-Content "$PSScriptRoot/store-notes/V1.3.0.json" -Raw | ConvertFrom-Json -AsHashtable).Keys
        $resources = ($locales -replace '^uz$', 'uz-Latn-UZ' | ForEach-Object { '<Resource Language="'+$_+'"/>' }) -join ''
        $writer.Write('<Package><Identity Name="BigTiger.BatteryHubbyBigTiger" Publisher="CN=58B631CD-0857-48C6-8421-18B89975C5C3" ProcessorArchitecture="x64" Version="1.3.0.0"/><Properties><DisplayName>BatteryHub for Windows</DisplayName></Properties><Resources>'+$resources+'</Resources><Applications><Application><VisualElements DisplayName="BatteryHub for Windows"/></Application></Applications></Package>')
        $writer.Dispose()
        $archive.Dispose()
    }
    $bundle = Get-Content "$PSScriptRoot/store-notes/V1.3.0.json" -Raw | ConvertFrom-Json -AsHashtable
    if ($bundle.Count -ne 26) { throw 'Wrong fixture language count' }
    $catalog = [ordered]@{}
    $media = @{}
    foreach ($lang in $bundle.Keys) {
        $catalog[$lang] = @{baseListing=@{title='BatteryHub for Windows';shortDescription='test';description="Text $lang";features=@('one')
            keywords=@('one','two');releaseNotes='old';images=@(1..5 | ForEach-Object {
                @{id="$lang-$_";imageType='Screenshot';fileStatus='Uploaded';description="Caption $_"}
            })}}
        $media[$lang] = @{title="Video $lang";imageList=@(@{id='thumb'});closedCaption="$lang.vtt"}
    }
    # Partner Center returns a mixture of omitted, null and empty inherited names.
    foreach ($lang in $bundle.Keys) {
        if ($lang -notmatch '-') { $catalog[$lang].baseListing.title=$null }
    }
    $catalog.ja.baseListing.Remove('title')
    $catalog.de.baseListing.title=''
    $catalog.'zh-cn'.baseListing.title='Localized title'
    $model = @{listings=$catalog;trailers=@(@{videoFileId='video';trailerAssets=$media})
        targetPublishMode='Immediate';visibility='Public';pricing=@{priceId='Free';isAdvancedPricingModel=$true;marketSpecificPricings=@{US=@{priceId='Free'}}}
        notesForCertification='private';fileUploadUrl='https://test.blob.core.windows.net/fake?sig=private'} | ConvertTo-Json -Depth 50
    $store = @{}
    function Start-Sleep($Seconds) { $delays.Add($Seconds) }
    $delays=[Collections.Generic.List[int]]::new()
    function node {
        if ($args[0] -notlike '*store-notes.mjs' -or $args.Count -ne 28) { throw 'Unexpected notes call' }
        $bundle | ConvertTo-Json -Compress
        Set-Variable -Scope 1 -Name LASTEXITCODE -Value 0
    }
    function aws {
        $op = $args[1]
        if ($op -eq 'list-objects-v2') {
            @{Contents=@($store.Keys | Where-Object { $_ -like '*/queue/*' } | ForEach-Object { @{Key=$_} })} | ConvertTo-Json -Compress
        } else {
            $key=$args[[array]::IndexOf($args,'--key')+1]
            switch ($op) {
                'put-object' {
                    $store[$key]=[IO.File]::ReadAllText($args[[array]::IndexOf($args,'--body')+1])
                    if ($key -like '*.cms' -and !$store[$key].StartsWith('-----BEGIN CMS-----')) {throw 'Unencrypted snapshot'}
                }
                'get-object' { [IO.File]::WriteAllText($args[-1],$(if($case -eq 'archive'){'bad'}else{$store[$key]})) }
                'delete-object' { $store.Remove($key) }
                default {throw "Unexpected operation $op"}
            }
        }
        Set-Variable -Scope 1 -Name LASTEXITCODE -Value 0
    }
    $storageEnv=@{}
    foreach($key in 'R2_ACCOUNT_ID','AWS_ACCESS_KEY_ID','AWS_SECRET_ACCESS_KEY','R2_BUCKET_NAME'){
        $storageEnv[$key]=[Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key,'a'*32)
    }
    $env:STORE_TENANT_ID = [guid]::NewGuid()
    $env:STORE_CLIENT_ID = [guid]::NewGuid()
    $env:ACTIONS_ID_TOKEN_REQUEST_URL = 'https://test.actions.githubusercontent.com/oidc?api-version=2.0'
    $env:ACTIONS_ID_TOKEN_REQUEST_TOKEN = 'test-only'
    $file = Get-Item -LiteralPath $Package
    $expectedName = $file.Name
    function Invoke-RestMethod($Method,$Uri,$Body,$Headers,$InFile,$ContentType,$MaximumRedirection,$OutFile) {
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
            if ($Method -eq 'Get' -and $case -like 'resume*') {
                $copy = [IO.Compression.ZipArchive]::new([IO.File]::Create($OutFile),'Create')
                try {
                    $entry = $copy.CreateEntry($expectedName).Open()
                    $bytes = [IO.File]::ReadAllBytes($file.FullName)
                    if ($case -eq 'resumeWrongHash') { $bytes[0] = $bytes[0] -bxor 1 }
                    $entry.Write($bytes,0,$bytes.Length)
                    $entry.Dispose()
                } finally { $copy.Dispose() }
                return
            }
            $content = [IO.Compression.ZipFile]::OpenRead($InFile)
            try {
                if ($content.Entries.Count -ne 1 -or $content.GetEntry($expectedName).Length -ne $file.Length) {
                    throw 'Incorrect package uploaded'
                }
            } finally { $content.Dispose() }
            if ($case -eq 'upload') { throw 'Simulated upload failure' }
            return
        }
        if ($Uri -notlike 'https://manage.devcenter.microsoft.com/v1.0/my/applications/9NZNK4HHV1Z3*') { throw 'Unexpected target' }
        if ($Headers.Authorization -cne 'Bearer fake') { throw 'Wrong Store authorization' }
        if ($Uri -like '*/9NZNK4HHV1Z3') {
            if ($case -eq 'transient' -and !$delays.Count) { throw [Net.Http.HttpRequestException]::new('test') }
            if ($case -eq 'unavailable') { throw [Net.Http.HttpRequestException]::new('test') }
            if ($case -eq 'check') { return @{id='9NZNK4HHV1Z3';pendingApplicationSubmission=@{id='234'}} }
            if ($case -eq 'wrongProduct') { return @{id='unexpected'} }
            if ($case -eq 'first') { return @{id='9NZNK4HHV1Z3'} }
            if ($case -like 'resume*') { return @{id='9NZNK4HHV1Z3';lastPublishedApplicationSubmission=@{id='123'};pendingApplicationSubmission=@{id='234'}} }
            return @{id='9NZNK4HHV1Z3';lastPublishedApplicationSubmission=@{id='123'};pendingApplicationSubmission=($case -eq 'pending')}
        }
        if ($Uri -like '*/submissions/123' -or $Uri -like '*/submissions') {
            $prior = if ($case -eq 'already') { $expectedName.Split('-')[1] } else { '0.9.9.0' }
            $item = $model | ConvertFrom-Json
            if ($case -eq 'paid') { $item.pricing.priceId='Tier1012' }
            $item | Add-Member -NotePropertyName id -NotePropertyValue $(if($Method -eq 'POST'){'234'}else{'123'})
            $item | Add-Member -NotePropertyName applicationPackages -NotePropertyValue @(@{fileName='old.msix';architecture='X64';version=$prior;fileStatus='Uploaded'})
            if ($Method -eq 'POST' -and $case -eq 'clone') { $item.listings.PSObject.Properties.Remove('id') }
            if ($case -eq 'missingDefault') { $item.listings.'en-us'.baseListing.title=$null }
            if ($case -eq 'blankTitle') { $item.listings.ja.baseListing | Add-Member -NotePropertyName title -NotePropertyValue '  ' }
            if ($case -eq 'badDefault') { $item.listings.'en-us'.baseListing.title='Other' }
            if ($case -eq 'writeFailure' -and $Method -eq 'POST') { throw [Net.Http.HttpRequestException]::new('test') }
            if ($case -eq 'baseline') { $item.listings.PSObject.Properties.Remove('ja') }
            return $item
        }
        if ($Method -eq 'PUT' -and $Uri -like '*/submissions/234') {
            $data = $Body | ConvertFrom-Json
            if ($data.applicationPackages[0].fileStatus -ne 'PendingDelete' -or
                $data.applicationPackages[1].fileName -ne $expectedName -or
                $data.applicationPackages[1].fileStatus -ne 'PendingUpload' -or
                $data.listings.'en-us'.baseListing.title -ne 'BatteryHub for Windows') { throw 'Draft modified incorrectly' }
            if ($null -ne $data.listings.fr.baseListing.title -or $data.listings.ja.baseListing.PSObject.Properties['title'] -or
                $data.listings.de.baseListing.title -cne '' -or $data.listings.'zh-cn'.baseListing.title -cne 'Localized title') { throw 'Changed inherited or localized title' }
            foreach ($code in $bundle.Keys) {
                if ($data.listings.$code.baseListing.releaseNotes -cne $bundle[$code]) { throw 'Bad translation' }
            }
            $store['draft']=$Body
            return
        }
        if ($Method -eq 'GET' -and $Uri -like '*/submissions/234') {
            $draftData=$store.draft | ConvertFrom-Json
            if ($case -like 'resume*') {
                $draftData | Add-Member -Force -NotePropertyName status -NotePropertyValue 'PendingCommit'
                if ($case -eq 'resumeBusy') { $draftData.status='Certification' }
                if ($case -eq 'resumeEdit') { $draftData.listings.de.baseListing.releaseNotes='other' }
            }
            $draftData.pricing.isAdvancedPricingModel=$false
            switch ($case) {
                'invalidFlag' { $draftData.pricing.isAdvancedPricingModel='false' }
                'lostTitle' { $draftData.listings.'zh-cn'.baseListing.title=$null }
                'image' { $draftData.listings.de.baseListing.images[2].id='other' }
                'subtitle' { $draftData.trailers[0].trailerAssets.fr.closedCaption=$null }
                'price' { $draftData.pricing.marketSpecificPricings.US.priceId='new' }
                'mode' { $draftData.targetPublishMode='Manual' }
                'package' { $draftData.applicationPackages[1].fileName='wrong.msix' }
                'notes' { $draftData.listings.th.baseListing.releaseNotes='old' }
                'keywords' { $draftData.listings.ko.baseListing.keywords=@() }
                'preview' { $draftData.trailers[0].trailerAssets.pl.imageList=@() }
                'video' { $draftData.trailers[0].videoFileId='other' }
                'caption' { $draftData.listings.ar.baseListing.images[0].description='changed' }
                'publishedMismatch' { $draftData.listings.vi.baseListing.description='changed' }
            }
            if ($case -like 'published*') {
                $draftData.applicationPackages=@(@{fileName=$expectedName;architecture='X64';version=$expectedName.Split('-')[1];fileStatus='Uploaded'})
            }
            return $draftData
        }
        if ($Uri -like '*/234/commit') { return }
        if ($Uri -like '*/234/status') {
            if ($case -like 'published*') { return @{status='Published'} }
            if ($case -eq 'rejected') { return @{status='CertificationFailed'} }
            return @{status='CommitStarted'}
        }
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
    foreach ($case in 'transient','unavailable') {
        $delays.Clear()
        $failure=''
        try { & "$PSScriptRoot/store-submit.ps1" -CheckOnly } catch { $failure=$_.Exception.Message }
        if (($case -eq 'transient' -and ($failure -or $delays.Count -ne 1)) -or
            ($case -eq 'unavailable' -and ($failure -notlike 'Partner Center GET*' -or $delays.Count -ne 2))) { throw "Retry failed $failure" }
        Write-Host "PASS $case"
    }
    $delays.Clear()
    foreach ($case in 'missingDefault','badDefault','blankTitle','lostTitle','writeFailure','first','pending','already','baseline','archive','clone','image','subtitle','price','mode',
        'package','keywords','preview','video','caption','notes','upload','paid','invalidFlag','update') {
        $calls = [Collections.Generic.List[string]]::new()
        $errorText = ''
        try { & "$PSScriptRoot/store-submit.ps1" -Package $file.FullName } catch { $errorText = $_.Exception.Message }
        $pattern = @{missingDefault='en-us.title';badDefault='title';blankTitle='ja.title';lostTitle='zh-cn.baseListing.title';writeFailure='Partner Center POST'
            first='Publish the first';pending='Pending Store';already='^$';upload='upload failed';update='^$'
            baseline='listings.ja';archive='archive readback';clone='listings.id';image='images';subtitle='closedCaption';price='priceId'
            keywords='keywords';preview='imageList';video='videoFileId';caption='description';paid='isAdvancedPricingModel';invalidFlag='isAdvancedPricingModel'
            mode='targetPublishMode';package='package changes';notes='releaseNotes'}[$case]
        if ($errorText -notmatch $pattern -or
            [bool]($calls -match '/commit$') -ne ($case -eq 'update') -or
            [bool]($calls -match '/submissions$') -ne ($case -notin 'missingDefault','badDefault','blankTitle','first','pending','already','baseline','archive')) {
            throw "Unexpected $case outcome $errorText ($calls)"
        }
        Write-Host "PASS $case"
    }
    foreach ($case in 'resumeWrongId','resumeBusy','resumeEdit','resumeWrongHash','resume') {
        $calls.Clear()
        $errorText = ''
        $draftId = if ($case -eq 'resumeWrongId') { '235' } else { '234' }
        try { & "$PSScriptRoot/store-submit.ps1" -Package $file.FullName -ResumeDraft $draftId } catch { $errorText=$_.Exception.Message }
        $pattern = @{resumeWrongId='Unexpected pending';resumeBusy='draft state';resumeEdit='releaseNotes';resumeWrongHash='digest mismatch';resume='^$'}[$case]
        if ($errorText -notmatch $pattern -or ($calls -match '^(PUT |POST /v1.0/.*/submissions$)') -or
            [bool]($calls -match '/commit$') -ne ($case -eq 'resume')) {
            throw "Unexpected $case outcome $errorText ($calls)"
        }
        Write-Host "PASS $case"
    }
    if ($delays.Count) { throw 'Unexpected retry of write or validation failure' }
    $summary=Get-Content $env:GITHUB_STEP_SUMMARY -Raw
    if ($summary -notmatch 'ja.title' -or $summary -match 'private|https://|sig=') { throw 'Unsafe or missing job summary' }
    foreach($case in 'waiting','rejected','publishedMismatch','published','empty'){
        $calls.Clear()
        $errorText=''
        try { & "$PSScriptRoot/store-submit.ps1" -VerifyOnly } catch { $errorText=$_.Exception.Message }
        $pattern=@{waiting='^$';rejected='CertificationFailed';publishedMismatch='metadata or package differs';published='^$';empty='^$'}[$case]
        if ($errorText -notmatch $pattern -or ($calls -match '^(PUT|POST) /v1.0/') -or
            [bool]($store.Keys -like '*/queue/*') -ne ($case -notin 'published','empty')) { throw "Audit $case failed: $errorText" }
        Write-Host "PASS $case"
    }
} finally {
    $env:GITHUB_STEP_SUMMARY=$originalSummary
    $env:STORE_CHECK_ARCHIVE=$originalArchive
    if ($storageEnv) { foreach($key in $storageEnv.Keys){ [Environment]::SetEnvironmentVariable($key,$storageEnv[$key]) } }
    if ($scratch) { $scratch.Delete($true) }
    $env:STORE_TENANT_ID, $env:STORE_CLIENT_ID, $env:ACTIONS_ID_TOKEN_REQUEST_URL, $env:ACTIONS_ID_TOKEN_REQUEST_TOKEN = $old
}
