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
# Runs an openssl step that needs the key's password. It's asked for once, then kept encrypted by Windows so that
# only this account on this PC can read it. Anything running as this account can too: delete the file to be asked again.
$passFile = "$KeyFile.password"
function WithKey($what, $run) {
    foreach ($try in 1..3) {
        if (-not (Test-Path $passFile)) {
            Read-Host 'Password of your signing key (this PC will remember it)' -AsSecureString | ConvertFrom-SecureString | Set-Content $passFile
        }
        try {
            $env:OCCAM_KEY_PASSWORD = [Net.NetworkCredential]::new('', (Get-Content $passFile | ConvertTo-SecureString)).Password
            $result = & $run
            if ($LASTEXITCODE -eq 0) { return $result }
        } catch { Write-Host $_ } finally { $env:OCCAM_KEY_PASSWORD = $null }
        Remove-Item $passFile
        Write-Host "$what did not work. Most likely the password is wrong." -ForegroundColor Yellow
    }
    throw "$what failed three times. Run this again to retry."
}
function PublicKey {
    $m = WithKey 'Reading the signing key' { & $openssl rsa -in $KeyFile -passin env:OCCAM_KEY_PASSWORD -noout -modulus }
    ($m -replace '^Modulus=', '').Trim().ToLower()
}

# No public half yet: first run, or one that stopped halfway. An existing key is kept.
if ((Get-Item $pub).Length -eq 0) {
    if (-not (Test-Path $KeyFile)) {
        New-Item -ItemType Directory -Force (Split-Path $KeyFile) | Out-Null
        Write-Host 'Choose a strong password for your new signing key. You need it again on another PC, or to restore a backup.'
        & $openssl genpkey -quiet -algorithm RSA -pkeyopt rsa_keygen_bits:3072 -aes256 -out "$KeyFile.new"; Check 'Creating the signing key'
        Move-Item "$KeyFile.new" $KeyFile
    }
    Write-Host "Your key is $KeyFile. If its password is lost, delete it and run this again."
    [IO.File]::WriteAllText("$PWD\$pub", (PublicKey))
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
if (-not $NoPublish) { Start-Process notepad "$out\notes.txt"; Read-Host "Rewrite what's new in Notepad, save it, then press Enter here" -AsSecureString | Out-Null }
$notes = [IO.File]::ReadAllText("$PWD\$out\notes.txt")
[IO.File]::WriteAllText("$PWD\$out\update.txt", "build=$build`nsha256=$hash`n`n$notes")
WithKey 'Signing' { & $openssl dgst -sha256 -sign $KeyFile -passin env:OCCAM_KEY_PASSWORD -out "$out\update.txt.sig" "$out\update.txt" }
Write-Host "Build $build is signed: $out"
if ($NoPublish) { return }
if ((Read-Host "Publish build $build for everyone? (yes/no)") -ne 'yes') { return }
gh release create "build-$build" "$out\Occam.exe" "$out\update.txt" "$out\update.txt.sig" --title "Build $build" --notes-file "$out\notes.txt" --latest --target (git rev-parse HEAD); Check 'Publishing'
Write-Host "Build $build is published."
