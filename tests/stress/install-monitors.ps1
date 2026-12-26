# Installs two virtual monitors on a Windows machine, for `monitors.ps1`.
#
# For a machine of CI, which is thrown away afterwards, and with the rights of
# an administrator: it installs a display driver. That is the Virtual Display
# Driver (MIT), signed by its authors; both downloads are held to the content
# they had when this was written.

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$folder = Join-Path ([IO.Path]::GetTempPath()) 'cantara-monitors'
New-Item -ItemType Directory -Force $folder | Out-Null

function Get-Checked($name, $address, $hash) {
    $archive = Join-Path $folder "$name.zip"
    Invoke-WebRequest $address -OutFile $archive -UseBasicParsing
    if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $hash) {
        throw "$address is not the file it was"
    }
    Expand-Archive $archive (Join-Path $folder $name) -Force
}

Get-Checked 'driver' `
    'https://github.com/VirtualDrivers/Virtual-Display-Driver/releases/download/26.12.3/VirtualDisplayDriver-x64.Driver.Only.zip' `
    '9238068c6288e05445381e7bfb111d71e1a554d44f5f9293d5156d181c83c066'
Get-Checked 'nefcon' `
    'https://github.com/nefarius/nefcon/releases/download/v1.21.1/nefcon_v1.21.1.zip' `
    '28292f4b1417484db6ad23c47ffc18ea99d3de3bdb3bbbe60c8ed11703a3780a'

$driver = Get-ChildItem $folder/driver -Recurse -Filter '*.inf' | Select-Object -First 1
$nefcon = Get-ChildItem $folder/nefcon -Recurse -Filter 'nefconc.exe' |
    Where-Object FullName -Match 'x64' | Select-Object -First 1

# The driver reads how many monitors it has, and of which sizes, from here.
$settings = Get-ChildItem $folder/driver -Recurse -Filter 'vdd_settings.xml' | Select-Object -First 1
$document = [xml](Get-Content $settings.FullName -Raw)
$document.vdd_settings.monitors.count = '2'
$resolutions = $document.vdd_settings.resolutions
$resolutions.RemoveAll()
foreach ($size in @(1280, 800), @(1600, 900)) {
    $resolution = $document.CreateElement('resolution')
    foreach ($part in @('width', $size[0]), @('height', $size[1]), @('refresh_rate', 60)) {
        $element = $document.CreateElement($part[0])
        $element.InnerText = $part[1]
        $resolution.AppendChild($element) | Out-Null
    }
    $resolutions.AppendChild($resolution) | Out-Null
}
New-Item -ItemType Directory -Force C:\VirtualDisplayDriver | Out-Null
$document.Save('C:\VirtualDisplayDriver\vdd_settings.xml')

# Whoever signed it is trusted, or Windows would ask, and nobody is there.
$catalogue = Get-ChildItem $driver.Directory -Filter '*.cat' | Select-Object -First 1
$certificate = (Get-AuthenticodeSignature $catalogue.FullName).SignerCertificate
$store = [Security.Cryptography.X509Certificates.X509Store]::new('TrustedPublisher', 'LocalMachine')
$store.Open('ReadWrite')
$store.Add($certificate)
$store.Close()

& $nefcon.FullName --create-device-node --class-name Display `
    --class-guid 4D36E968-E325-11CE-BFC1-08002BE10318 --hardware-id Root\MttVDD
if ($LASTEXITCODE -notin 0, 3010) { throw "no device was made ($LASTEXITCODE)" }
& $nefcon.FullName --install-driver --inf-path $driver.FullName
if ($LASTEXITCODE -notin 0, 3010) { throw "the driver was not installed ($LASTEXITCODE)" }
