# Gets Mesa into the folder "mesa": it draws on computers without a graphics
# card, like GitHub's.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$mesa = 'https://github.com/pal1000/mesa-dist-win/releases/download/26.3.3/mesa3d-26.3.3-release-msvc.7z'
curl.exe --fail --location --silent --show-error --retry 3 --output mesa.7z $mesa
if ((Get-FileHash mesa.7z).Hash -ne '13e1eac06eae95235d9fc539479e76249aae620073db2a9f3724c25a4d92f48c') { throw 'Mesa has another checksum' }
7z e -y -bso0 -omesa mesa.7z x64/opengl32.dll x64/libgallium_wgl.dll
