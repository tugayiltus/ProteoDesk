Name:       proteodesk
Version:    1.5.5
Release:    0
Summary:    RPM package
License:    AGPL-3.0
URL:        https://github.com/tugayiltus/ProteoDesk
Vendor:     ProteoDesk
Requires:   gtk3 libxcb libXfixes alsa-lib libva2 gstreamer1-plugins-base
Recommends: libayatana-appindicator-gtk3 libxdo

# https://docs.fedoraproject.org/en-US/packaging-guidelines/Scriptlets/

# Libraries that other packages also ship (Flutter engine, Sciter) have the same build ID there.
# Without the links in /usr/lib/.build-id the packages can be installed beside each other.
%global _build_id_links none

%description
Open-source remote desktop client for your own server, written in Rust.

%prep
# we have no source, so nothing here

%build
# we have no source, so nothing here

%global __python %{__python3}

%install
mkdir -p %{buildroot}/usr/bin/
mkdir -p %{buildroot}/usr/share/proteodesk/
mkdir -p %{buildroot}/usr/share/proteodesk/files/
mkdir -p %{buildroot}/usr/share/icons/hicolor/256x256/apps/
mkdir -p %{buildroot}/usr/share/icons/hicolor/scalable/apps/
install -m 755 $HBB/target/release/proteodesk %{buildroot}/usr/bin/proteodesk
install $HBB/libsciter-gtk.so %{buildroot}/usr/share/proteodesk/libsciter-gtk.so
install $HBB/res/proteodesk.service %{buildroot}/usr/share/proteodesk/files/
install $HBB/res/128x128@2x.png %{buildroot}/usr/share/icons/hicolor/256x256/apps/proteodesk.png
install $HBB/res/scalable.svg %{buildroot}/usr/share/icons/hicolor/scalable/apps/proteodesk.svg
install $HBB/res/proteodesk.desktop %{buildroot}/usr/share/proteodesk/files/
install $HBB/res/proteodesk-link.desktop %{buildroot}/usr/share/proteodesk/files/

%files
/usr/bin/proteodesk
/usr/share/proteodesk/libsciter-gtk.so
/usr/share/proteodesk/files/proteodesk.service
/usr/share/icons/hicolor/256x256/apps/proteodesk.png
/usr/share/icons/hicolor/scalable/apps/proteodesk.svg
/usr/share/proteodesk/files/proteodesk.desktop
/usr/share/proteodesk/files/proteodesk-link.desktop
/usr/share/proteodesk/files/__pycache__/*

%changelog
# let's skip this for now

%pre
# can do something for centos7
case "$1" in
  1)
    # for install
  ;;
  2)
    # for upgrade
    systemctl stop proteodesk || true
  ;;
esac

%post
cp /usr/share/proteodesk/files/proteodesk.service /etc/systemd/system/proteodesk.service
cp /usr/share/proteodesk/files/proteodesk.desktop /usr/share/applications/
cp /usr/share/proteodesk/files/proteodesk-link.desktop /usr/share/applications/
systemctl daemon-reload
systemctl enable proteodesk
systemctl start proteodesk
update-desktop-database

%preun
case "$1" in
  0)
    # for uninstall
    systemctl stop proteodesk || true
    systemctl disable proteodesk || true
    rm /etc/systemd/system/proteodesk.service || true
  ;;
  1)
    # for upgrade
  ;;
esac

%postun
case "$1" in
  0)
    # for uninstall
    rm /usr/share/applications/proteodesk.desktop || true
    rm /usr/share/applications/proteodesk-link.desktop || true
    update-desktop-database
  ;;
  1)
    # for upgrade
  ;;
esac
