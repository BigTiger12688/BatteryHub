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
    foreach ($code in $Snapshot.listings.Keys) {
        $base = $Snapshot.listings[$code].baseListing
        foreach ($key in 'title','description','shortDescription','features','keywords','images') {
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

function Assert-StoreMatch($Expected,$Submission,[string]$Stage) {
    $actual = Get-StoreSnapshot $Submission
    $diff = @(Compare-StoreFields $Expected $actual)
    if ($diff.Count) {
        throw "Unexpected Store changes at $Stage ($($diff.Count)): $(($diff | Select-Object -First 30) -join ', ')"
    }
}

function Assert-StorePackages($Submission,$Old,$New) {
    $packages = @($Submission.applicationPackages)
    $delete = @($packages | Where-Object { $_.fileName -ceq $Old -and $_.fileStatus -eq 'PendingDelete' })
    $add = @($packages | Where-Object { $_.fileName -ceq $New -and $_.fileStatus -in 'PendingUpload','Uploaded' })
    if ($packages.Count -ne 2 -or $delete.Count -ne 1 -or $add.Count -ne 1) {
        throw 'Unexpected Store package changes before commit'
    }
}
