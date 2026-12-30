# Compare data, not draft IDs, upload SAS URLs or processing state.
function Get-StoreSnapshot($Submission) {
    $result = [ordered]@{}
    foreach ($property in $Submission.PSObject.Properties) {
        if ($property.Name -in @('id','friendlyName','status','statusDetails','fileUploadUrl',
            'applicationPackages','notesForCertification','createdDate','lastModifiedDate')) { continue }
        $result[$property.Name] = $property.Value
    }
    # Never archive upload URLs, credentials, or the reviewer's private notes.
    $json = ConvertTo-Json -InputObject $result -Depth 100 -Compress -WarningAction Stop
    if ($json -match '(?i)([?&](sig|access_token|token)=|Bearer [A-Za-z0-9_-]{16,})') {
        throw 'Snapshot contains unexpected credentials'
    }
    return ($json | ConvertFrom-Json -AsHashtable -Depth 100)
}

# Widget store listings and package resources use the same locale set.
function Get-WidgetLanguages {
    $header = Get-Content "$PSScriptRoot/../src/lang/labels.tsv" -Encoding utf8 -First 1
    $codes = @('en-US','zh-CN') + @(($header -split "`t") | Select-Object -Skip 1 | ForEach-Object {
        ($_ -split '=',2)[0] -replace '^uz$', 'uz-Latn-UZ'
    })
    if ($codes.Count -lt 26 -or ($codes | Sort-Object -Unique).Count -ne $codes.Count) {
        throw 'Unexpected widget language set'
    }
    return $codes
}

function Assert-WidgetLanguages([string[]]$Languages, [switch]$Manifest) {
    $required = @(Get-WidgetLanguages)
    # Only the Store API may return neutral uz. Windows registration requires uz-Latn-UZ.
    if (!$Manifest) { $Languages = $Languages -replace '^uz$', 'uz-Latn-UZ' }
    $missing = @($required | Where-Object { $_ -notin $Languages })
    if ($missing.Count -or @($Languages | Sort-Object -Unique).Count -ne $Languages.Count -or
        ($Manifest -and $Languages.Count -ne $required.Count)) {
        throw "Invalid widget languages. Missing: $($missing -join ', '). Check duplicate or unexpected locales."
    }
}

# A localized Store title can be omitted when the package supplies the name.
# Validate the fallback, never materialize it in a snapshot or in the outgoing JSON.
function Assert-StoreTitles($Snapshot, [switch]$ForWidget) {
    $expectedName = if ($ForWidget) { 'BatteryHub Game Bar Widget' } else { 'BatteryHub for Windows' }
    $reference = $Snapshot.listings['en-us'].baseListing.title
    if ($reference -isnot [string] -or [string]::IsNullOrWhiteSpace($reference)) {
        throw 'Incomplete Store listing: en-us.title'
    }
    $known = Get-Content -Raw "$PSScriptRoot/store-notes/V1.3.0.json" | ConvertFrom-Json -AsHashtable
    $inherited = @()
    foreach ($code in $Snapshot.listings.Keys) {
        $listing = $Snapshot.listings[$code].baseListing
        if (!$listing) { throw "Incomplete Store listing: $code.baseListing" }
        $title = $listing.title
        if ($title -is [string] -and ![string]::IsNullOrWhiteSpace($title)) { continue }
        $locale = $code -replace '^uz-latn-uz$', 'uz'
        if (($null -ne $title -and ($title -isnot [string] -or $title.Length)) -or
            $reference -cne $expectedName -or $locale -notin $known.Keys) {
            throw "Incomplete Store listing: $code.title"
        }
        $inherited += $code
    }
    if ($inherited.Count) { Write-Host "Package title fallback ($($inherited.Count)): $($inherited -join ', ')" }
}

function Assert-StoreManifest($Manifest, [switch]$ForWidget) {
    $expected = if ($ForWidget) { 'BatteryHub Game Bar Widget' } else { 'BatteryHub for Windows' }
    if ($Manifest.Package.Properties.DisplayName -cne $expected -or
        $Manifest.Package.Applications.Application.VisualElements.DisplayName -cne $expected) {
        throw 'Unexpected Store package display name'
    }
    $languages = @($Manifest.Package.Resources.Resource.Language)
    if ($ForWidget) { Assert-WidgetLanguages -Manifest -Languages $languages }
    else {
        $required = Get-Content -Raw "$PSScriptRoot/store-notes/V1.3.0.json" | ConvertFrom-Json -AsHashtable
        if (@($languages | Sort-Object -Unique).Count -ne $languages.Count -or
            @($required.Keys -replace '^uz$', 'uz-Latn-UZ' | Where-Object { $_ -notin $languages }).Count) {
            throw 'Incomplete Store package languages'
        }
    }
}

function Assert-WidgetBaseline($Snapshot) {
    if (!$Snapshot.listings -or !$Snapshot.pricing -or !$Snapshot.visibility -or !$Snapshot.targetPublishMode) {
        throw 'Incomplete widget listing'
    }
    Assert-WidgetLanguages -Languages @($Snapshot.listings.Keys)
    Assert-StoreTitles $Snapshot -ForWidget
    foreach ($code in $Snapshot.listings.Keys) {
        $listing = $Snapshot.listings[$code].baseListing
        foreach ($key in 'description','shortDescription','keywords','features','images') {
            if (!$listing[$key]) { throw "Incomplete widget content: $code.$key" }
        }
        $shots = @($listing.images | Where-Object imageType -eq 'Screenshot')
        $ids = foreach ($shot in $shots) {
            if ($shot.fileStatus -ne 'Uploaded' -or !($shot.id -or $shot.fileName)) {
                throw "Invalid widget screenshot: $code"
            }
            if ($shot.id) { $shot.id } else { $shot.fileName }
        }
        if (@($ids | Sort-Object -Unique).Count -lt 2) { throw "Missing widget screenshot: $code" }
    }
}

function Assert-StoreBaseline($Snapshot) {
    if (!$Snapshot.pricing -or !$Snapshot.visibility -or !$Snapshot.targetPublishMode -or
        !$Snapshot.listings -or !$Snapshot.trailers) { throw 'Published Store metadata is incomplete' }
    $missing = [Collections.Generic.List[string]]::new()
    # The published response itself may be incomplete. Retain the verified language
    # floor without restricting subsequent releases to the original set.
    $original = Get-Content -Raw "$PSScriptRoot/store-notes/V1.3.0.json" | ConvertFrom-Json -AsHashtable
    foreach ($code in $original.Keys) {
        if ($code -notin $Snapshot.listings.Keys) { $missing.Add("listings.$code") }
    }
    if ($missing.Count) { throw "Incomplete Store listing: $($missing -join ', ')" }
    Assert-StoreTitles $Snapshot
    foreach ($code in $Snapshot.listings.Keys) {
        $base = $Snapshot.listings[$code].baseListing
        foreach ($key in 'description','shortDescription','features','keywords','images') {
            if (!$base[$key]) { $missing.Add("$code.$key") }
        }
        $shots = @($base.images | Where-Object imageType -eq 'Screenshot')
        if (!$shots.Count -or ($code -in $original.Keys -and $shots.Count -lt 5)) { $missing.Add("$code.screenshots") }
        foreach ($image in $base.images) {
            if ($image.fileStatus -ne 'Uploaded' -or !($image.id -or $image.fileName)) { $missing.Add("$code.invalidImage") }
        }
        $media = @($Snapshot.trailers | Where-Object { $_.trailerAssets -and $_.trailerAssets[$code] })
        if (!$media.Count -or !($media | Where-Object {
            ($_.videoFileId -or $_.videoFileName) -and $_.trailerAssets[$code].title -and $_.trailerAssets[$code].imageList
        })) { $missing.Add("$code.trailer") }
    }
    if ($missing.Count) { throw "Incomplete Store listing: $($missing -join ', ')" }
}

# JSON object property order is not significant. Keep array order, including screenshot order.
function Write-CanonicalValue($Value) {
    if ($Value -is [Collections.IDictionary]) {
        $ordered = [ordered]@{}
        [string[]]$names = @($Value.Keys)
        [array]::Sort($names,[StringComparer]::Ordinal)
        foreach ($key in $names) { $ordered[$key] = Write-CanonicalValue $Value[$key] }
        return $ordered
    }
    if ($Value -is [array]) {
        $items = [Collections.Generic.List[object]]::new()
        foreach ($item in $Value) { $items.Add((Write-CanonicalValue $item)) }
        return ,$items.ToArray()
    }
    return $Value
}

function Get-StoreDigest($Value) {
    $json = ConvertTo-Json -InputObject (Write-CanonicalValue $Value) -Depth 100 -Compress -WarningAction Stop
    return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($json)))
}

function Compare-StoreFields($Before,$After,[string]$Path='store') {
    if ($Before -is [Collections.IDictionary] -and $After -is [Collections.IDictionary]) {
        foreach ($name in $Before.Keys) {
            if (!$After.Contains($name)) { "$Path.$name (missing)" }
            else { Compare-StoreFields $Before[$name] $After[$name] "$Path.$name" }
        }
        foreach ($name in $After.Keys) { if (!$Before.Contains($name)) { "$Path.$name (added)" } }
    } elseif ($Before -is [array] -and $After -is [array]) {
        if ($Before.Count -ne $After.Count) { "$Path (count $($Before.Count) -> $($After.Count))" }
        else { for ($i=0; $i -lt $Before.Count; $i++) { Compare-StoreFields $Before[$i] $After[$i] "$Path[$i]" } }
    } elseif (![object]::Equals($Before,$After)) { $Path }
}

# Partner Center can recompute this account capability after a PUT. It is
# unrelated to the actual Free tier. Keep raw snapshots and all price fields.
function Test-FreePricingFlag($Snapshot) {
    return ($Snapshot.pricing.priceId -ceq 'Free' -and $Snapshot.pricing.isAdvancedPricingModel -is [bool])
}

function Assert-StoreMatch($Expected,$Submission,[string]$Stage) {
    $actual = Get-StoreSnapshot $Submission
    $diff = @(Compare-StoreFields $Expected $actual)
    if ($Stage -eq 'saved draft' -and $diff.Count -eq 1 -and $diff[0] -ceq 'store.pricing.isAdvancedPricingModel' -and
        (Test-FreePricingFlag $Expected) -and (Test-FreePricingFlag $actual)) {
        Write-Host 'Store recomputed the account tier flag. Free price and all other fields match.'
        return
    }
    if ($diff.Count) {
        throw "Unexpected Store changes at $Stage ($($diff.Count)): $(($diff | Select-Object -First 30) -join ', ')"
    }
}

function Assert-UploadedPackage([uri]$Upload,[string]$Package) {
    $local = Get-Item -LiteralPath $Package
    $copy = [IO.Path]::GetTempFileName()
    try {
        try {
            $null = Invoke-RestMethod -Method Get -Uri $Upload -OutFile $copy -MaximumRedirection 0
        } catch { throw 'Cannot read the draft upload. No submission committed.' }
        $payload = [IO.Compression.ZipFile]::OpenRead($copy)
        try {
            $entry = $payload.GetEntry($local.Name)
            if ($payload.Entries.Count -ne 1 -or !$entry -or $entry.Length -ne $local.Length) {
                throw 'Unexpected draft upload contents'
            }
            $stream = $entry.Open()
            try { $hash = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash }
            finally { $stream.Dispose() }
            if ($hash -cne (Get-FileHash -LiteralPath $local.FullName -Algorithm SHA256).Hash) {
                throw 'Draft package digest mismatch'
            }
            Write-Host 'Verified uploaded package against the original Actions artifact.'
        } finally { $payload.Dispose() }
    } finally { Remove-Item -LiteralPath $copy -Force }
}

function Assert-StorePackages($Submission,$Old,$New) {
    $packages = @($Submission.applicationPackages)
    $delete = @($packages | Where-Object { $_.fileName -ceq $Old -and $_.fileStatus -eq 'PendingDelete' })
    $add = @($packages | Where-Object { $_.fileName -ceq $New -and $_.fileStatus -in 'PendingUpload','Uploaded' })
    if ($packages.Count -ne 2 -or $delete.Count -ne 1 -or $add.Count -ne 1) {
        throw 'Unexpected Store package changes before commit'
    }
}
