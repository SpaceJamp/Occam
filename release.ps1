# Makes a signed Occam release and publishes it on GitHub. The first run creates your signing key instead.
#   .\release.ps1              build, sign, ask, publish
#   .\release.ps1 -NoPublish   stop before publishing
param([string]$KeyFile = "$env:USERPROFILE\.occam\release-key.pem", [switch]$NoPublish)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:Path += ";$env:USERPROFILE\.cargo\bin"
$openssl = "$env:ProgramFiles\Git\usr\bin\openssl.exe"
$pub = 'assets\update-key.txt'
function Check($what) { if ($LASTEXITCODE -ne 0) { throw "$what failed" } }
function PublicKey {
    $m = & $openssl rsa -in $KeyFile -noout -modulus; Check 'Reading the signing key'
    ($m -replace '^Modulus=', '').Trim().ToLower()
}

# No public half yet: first run, or one that stopped halfway. An existing key is kept.
if ((Get-Item $pub).Length -eq 0) {
    if (-not (Test-Path $KeyFile)) {
        New-Item -ItemType Directory -Force (Split-Path $KeyFile) | Out-Null
        Write-Host 'Choose a strong password for your new signing key. You type it for every release.'
        & $openssl genpkey -quiet -algorithm RSA -pkeyopt rsa_keygen_bits:3072 -aes256 -out "$KeyFile.new"; Check 'Creating the signing key'
        Move-Item "$KeyFile.new" $KeyFile
    }
    Write-Host "Your key is $KeyFile. Type its password to read the public half (nothing shows while you type):"
    foreach ($try in 1..3) {
        try { $key = PublicKey; break } catch { Write-Host 'That did not work. Most likely a typo in the password.' }
    }
    if (-not $key) { throw "Could not read the key. Run this again to retry. If the password is lost, delete $KeyFile to start over." }
    [IO.File]::WriteAllText("$PWD\$pub", $key)
    Write-Host "Done. Back up $KeyFile and its password somewhere safe, and never share them."
    Write-Host "Then commit and push $pub, and run this again to publish."
    return
}
if (-not (Test-Path $KeyFile)) { throw "$KeyFile is missing. Restore your backup: copies people already have only accept that key." }

if (git status --porcelain) { throw 'Commit your changes first: a release must match a commit.' }
git fetch -q; Check 'git fetch'
if (-not $NoPublish -and (git rev-parse HEAD) -ne (git rev-parse origin/main)) { throw 'Push your commits first.' }
if (-not $NoPublish -and (gh repo view --json visibility -q .visibility) -ne 'PUBLIC') { throw 'The GitHub repo is private, so nobody could download the update.' }
if ((PublicKey) -ne (Get-Content $pub -Raw)) { throw "$KeyFile isn't the key Occam trusts ($pub)." }

cargo build --release --locked; Check 'The build'
$build = git rev-list --count HEAD
$out = 'target\publish'
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item target\release\Occam.exe $out -Force
$hash = (Get-FileHash "$out\Occam.exe" -Algorithm SHA256).Hash.ToLower()
# What's new, as people will read it: starts as the commit titles since the last release, then yours to rewrite.
git fetch -q --tags
$last = git tag --list 'build-*' --sort=-creatordate | Select-Object -First 1
$range = if ($last) { "$last..HEAD" } else { '-5' }
[IO.File]::WriteAllLines("$PWD\$out\notes.txt", [string[]](git log $range --format='- %s'))
if (-not $NoPublish) { Write-Host "Rewrite what's new in Notepad, save and close it."; Start-Process notepad "$out\notes.txt" -Wait }
$notes = [IO.File]::ReadAllText("$PWD\$out\notes.txt")
[IO.File]::WriteAllText("$PWD\$out\update.txt", "build=$build`nsha256=$hash`n`n$notes")
& $openssl dgst -sha256 -sign $KeyFile -out "$out\update.txt.sig" "$out\update.txt"; Check 'Signing'
Write-Host "Build $build is signed: $out"
if ($NoPublish) { return }
if ((Read-Host "Publish build $build for everyone? (yes/no)") -ne 'yes') { return }
gh release create "build-$build" "$out\Occam.exe" "$out\update.txt" "$out\update.txt.sig" --title "Build $build" --notes-file "$out\notes.txt" --latest --target (git rev-parse HEAD); Check 'Publishing'
