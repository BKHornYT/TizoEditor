"""Writes AppxManifest.xml for the Windows 11 menu entry; the file types come from src/engine.rs. Used by build.sh."""
import re, sys

engine = open("src/engine.rs", encoding="utf-8").read()
types = [t for name in ("VIDEOS", "PICTURES", "SOUNDS") for t in re.findall(r'"(\w+)"', re.search(name + r": &\[&str\] = &\[(.*?)\];", engine).group(1))]
version = re.search(r'^version = "([\d.]+)"', open("Cargo.toml", encoding="utf-8").read(), re.M).group(1)
clsid = "6B1E2C5A-9D3F-4C7B-8A11-5E0F2A7D94C3"
items = "\n".join(f'              <desktop5:ItemType Type=".{t}"><desktop5:Verb Id="TizoEdit" Clsid="{clsid}" /></desktop5:ItemType>' for t in types)
open(sys.argv[1], "w", encoding="utf-8", newline="\n").write(f'''<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10"
  xmlns:desktop4="http://schemas.microsoft.com/appx/manifest/desktop/windows10/4"
  xmlns:desktop5="http://schemas.microsoft.com/appx/manifest/desktop/windows10/5"
  xmlns:com="http://schemas.microsoft.com/appx/manifest/com/windows10"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap uap10 desktop4 desktop5 com rescap">
  <Identity Name="Tizo.TizoEditor" Publisher="CN=Tizo" Version="{version}.0" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>TizoEditor</DisplayName>
    <PublisherDisplayName>Tizo</PublisherDisplayName>
    <Logo>logo.png</Logo>
  </Properties>
  <Resources><Resource Language="en-us" /></Resources>
  <Dependencies><TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26100.0" /></Dependencies>
  <Capabilities><rescap:Capability Name="runFullTrust" /></Capabilities>
  <Applications>
    <Application Id="TizoEditor" Executable="tizo-editor.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="TizoEditor" Description="Quick video and picture editor" BackgroundColor="transparent" Square150x150Logo="logo.png" Square44x44Logo="logo.png" AppListEntry="none" />
      <Extensions>
        <desktop4:Extension Category="windows.fileExplorerContextMenus">
          <desktop4:FileExplorerContextMenus>
{items}
          </desktop4:FileExplorerContextMenus>
        </desktop4:Extension>
        <com:Extension Category="windows.comServer">
          <com:ComServer>
            <com:SurrogateServer DisplayName="TizoEditor menu">
              <com:Class Id="{clsid}" Path="tizo_menu.dll" ThreadingModel="STA" />
            </com:SurrogateServer>
          </com:ComServer>
        </com:Extension>
      </Extensions>
    </Application>
  </Applications>
</Package>
''')
