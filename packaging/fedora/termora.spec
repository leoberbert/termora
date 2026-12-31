Name:           termora
# The release as its tag spells it.
%global release_tag 1.1.0
Version:        1.1.0
Release:        1%{?dist}
Summary:        Terminal emulator with SSH session management

License:        GPL-3.0-only
URL:            https://github.com/leoberbert/termora
# Release tarball with vendored crates: `just vendor` output plus sources.
Source0:        %{name}-%{release_tag}-vendored.tar.gz

ExclusiveArch:  x86_64 aarch64
# Needs Rust >= 1.93 (Cargo.toml rust-version). Fedora's own toolchain may be
# older; CI builds with rustup and passes --nodeps.
BuildRequires:  cargo >= 1.93
BuildRequires:  rust >= 1.93
BuildRequires:  just
BuildRequires:  libxkbcommon-devel
BuildRequires:  desktop-file-utils
BuildRequires:  libappstream-glib

Requires:       adwaita-icon-theme
Requires:       openssh-clients
Requires:       libxkbcommon
Requires:       libxkbcommon-x11
Requires:       libwayland-client
Requires:       libwayland-egl
Requires:       libX11-xcb
Requires:       libXi
Requires:       libglvnd-egl
Requires:       vulkan-loader
Recommends:     gnome-keyring
Recommends:     google-noto-sans-mono-fonts

%global debug_package %{nil}

%description
Termora is a terminal emulator with SSH session management, tunnels, SFTP and
broadcast, derived from COSMIC Terminal. It uses the system OpenSSH client and
stores secrets only in the Secret Service.

%prep
%autosetup -n %{name}-%{release_tag}

%build
just build-vendored

%install
just rootdir=%{buildroot} install

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/io.github.leoberbert.Termora.desktop
appstream-util validate-relax --nonet %{buildroot}%{_metainfodir}/io.github.leoberbert.Termora.metainfo.xml

%files
%license LICENSE
%doc README.md CHANGELOG.md
%{_bindir}/termora
%{_datadir}/applications/io.github.leoberbert.Termora.desktop
%{_metainfodir}/io.github.leoberbert.Termora.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/io.github.leoberbert.Termora.svg

%changelog
* Thu Dec 31 2026 Leonardo Berbert <leo4berbert@gmail.com> - 1.1.0-1
- File manager for local terminals.

* Tue Dec 29 2026 Leonardo Berbert <leo4berbert@gmail.com> - 1.0.0-1
- First stable release.
