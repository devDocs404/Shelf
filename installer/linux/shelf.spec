Name:           shelf
Version:        %{_version}
Release:        1%{?dist}
Summary:        Ultra-light native Rust app catalog and launcher
License:        MIT
URL:            https://github.com/devDocs404/Shelf
BuildArch:      %{_arch}
# Found by library, since Fedora and openSUSE name these packages differently. rpmbuild adds the
# libraries Shelf is linked to by itself.
Requires:       libvulkan.so.1()(64bit), libwayland-client.so.0()(64bit)

%description
Discover open-source desktop apps from GitHub Releases, track personal
repositories or sync a personal shelf.json, and manage updates cleanly.

%install
rm -rf %{buildroot}
mkdir -p %{buildroot}/usr/bin
mkdir -p %{buildroot}/usr/share/applications
mkdir -p %{buildroot}/usr/share/icons/hicolor/256x256/apps
mkdir -p %{buildroot}/usr/share/metainfo
mkdir -p %{buildroot}/usr/share/licenses/%{name}
install -m 0755 %{_bin_path} %{buildroot}/usr/bin/shelf
install -m 0644 %{_repo_root}/installer/linux/shelf.desktop %{buildroot}/usr/share/applications/shelf.desktop
install -m 0644 %{_repo_root}/assets/shelf-256.png %{buildroot}/usr/share/icons/hicolor/256x256/apps/shelf.png
install -m 0644 %{_repo_root}/installer/linux/io.github.devdocs404.shelf.metainfo.xml %{buildroot}/usr/share/metainfo/io.github.devdocs404.shelf.metainfo.xml
install -m 0644 %{_repo_root}/LICENSE %{buildroot}/usr/share/licenses/%{name}/LICENSE

%files
/usr/bin/shelf
/usr/share/applications/shelf.desktop
/usr/share/icons/hicolor/256x256/apps/shelf.png
/usr/share/metainfo/io.github.devdocs404.shelf.metainfo.xml
/usr/share/licenses/%{name}/LICENSE
