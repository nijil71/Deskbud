# desk.rs zip(): paths in DESKBUD_ZIP_IN (one per line), the zip's path in DESKBUD_ZIP_OUT
$ErrorActionPreference = 'Stop'
try {
  Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
  # (over the empty file that holds its name)
  $zip = New-Object IO.Compression.ZipArchive ([IO.File]::Open($env:DESKBUD_ZIP_OUT, 'Create')), 'Create', $false, ([Text.Encoding]::UTF8)
  $used = @{}
  function Add-One([string]$file, [string]$name) {
    # two files of the same name from different folders both go in
    $n = $name; $k = 2
    while ($used.ContainsKey($n)) { $n = [IO.Path]::GetFileNameWithoutExtension($name) + " ($k)" + [IO.Path]::GetExtension($name); $k++ }
    $used[$n] = $true
    # a file that's open in another program can still be read
    $in = [IO.File]::Open($file, 'Open', 'Read', 'ReadWrite, Delete')
    try {
      $e = $zip.CreateEntry($n, 'Fastest')
      $t = [IO.File]::GetLastWriteTime($file)
      if ($t.Year -ge 1980 -and $t.Year -le 2107) { $e.LastWriteTime = $t }
      $o = $e.Open(); try { $in.CopyTo($o) } finally { $o.Dispose() }
    } finally { $in.Dispose() }
  }
  try {
    foreach ($p in ($env:DESKBUD_ZIP_IN -split "`n" | Where-Object { $_ })) {
      if ([IO.Directory]::Exists($p)) {
        $root = $p.TrimEnd('\'); $any = $false
        # the folder as its files spell it: a short path (C:\Users\RUNNER~1) comes back longer
        $first = Get-ChildItem -LiteralPath $root -Force | Select-Object -First 1
        $long = if ($first) { [IO.Path]::GetDirectoryName($first.FullName) } else { $root }
        $base = [IO.Path]::GetFileName($long)
        foreach ($f in Get-ChildItem -LiteralPath $root -Recurse -Force -File) { $any = $true; Add-One $f.FullName (($base + $f.FullName.Substring($long.Length)) -replace '\\', '/') }
        # empty folders are kept too
        foreach ($d in Get-ChildItem -LiteralPath $root -Recurse -Force -Directory) { if (-not [IO.Directory]::EnumerateFileSystemEntries($d.FullName).GetEnumerator().MoveNext()) { [void]$zip.CreateEntry((($base + $d.FullName.Substring($long.Length)) -replace '\\', '/') + '/') } }
        if (-not $any) { [void]$zip.CreateEntry("$base/") }
      } else { Add-One $p ([IO.Path]::GetFileName($p)) }
    }
  } finally { $zip.Dispose() }
} catch { [Console]::Error.WriteLine($_.Exception.GetBaseException().Message); exit 1 }
