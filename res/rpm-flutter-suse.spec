Name:       proteodesk
Version:    1.5.5
Release:    0
Summary:    RPM package
License:    AGPL-3.0
URL:        https://github.com/tugayiltus/ProteoDesk
Vendor:     ProteoDesk
Requires:   gtk3 libxcb1 libXfixes3 alsa-utils libXtst6 libva2 gstreamer-plugins-base gstreamer-plugin-pipewire
Recommends: libayatana-appindicator3-1 xdotool libdrm.so.2()(64bit) libEGL.so.1()(64bit) libGLESv2.so.2()(64bit)
Provides:   libdesktop_drop_plugin.so()(64bit), libdesktop_multi_window_plugin.so()(64bit), libfile_selector_linux_plugin.so()(64bit), libflutter_custom_cursor_plugin.so()(64bit), libflutter_linux_gtk.so()(64bit), libscreen_retriever_plugin.so()(64bit), libtray_manager_plugin.so()(64bit), liburl_launcher_linux_plugin.so()(64bit), libwindow_manager_plugin.so()(64bit), libwindow_size_plugin.so()(64bit), libtexture_rgba_renderer_plugin.so()(64bit)
# libdrmtap is dlopen-ed by the root service only when DRM capture is on, and falls back if it cannot
# load, so its own dependencies (newer glibc, EGL, libdrm) must not become requirements of the package.
%global __requires_exclude_from ^/usr/lib/proteodesk/.*$
%global __provides_exclude_from ^/usr/lib/proteodesk/.*$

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

# %global __python %{__python3}

%install

mkdir -p "%{buildroot}/usr/share/proteodesk" && cp -r ${HBB}/flutter/build/linux/x64/release/bundle/* -t "%{buildroot}/usr/share/proteodesk"
mkdir -p "%{buildroot}/usr/bin"
install -Dm 644 $HBB/res/proteodesk.service -t "%{buildroot}/usr/share/proteodesk/files"
install -Dm 644 $HBB/res/proteodesk.desktop -t "%{buildroot}/usr/share/proteodesk/files"
install -Dm 644 $HBB/res/proteodesk-link.desktop -t "%{buildroot}/usr/share/proteodesk/files"
install -Dm 644 $HBB/res/128x128@2x.png "%{buildroot}/usr/share/icons/hicolor/256x256/apps/proteodesk.png"
install -Dm 644 $HBB/res/scalable.svg "%{buildroot}/usr/share/icons/hicolor/scalable/apps/proteodesk.svg"
mkdir -p "%{buildroot}/usr/lib/proteodesk"
so=$(find "${DRMTAP_PREBUILT_DIR:-${HBB}/third_party/libdrmtap/build-pkg}" -maxdepth 1 -type f -name 'libdrmtap.so.0.*' 2>/dev/null || true)
if [ -n "$so" ]; then install -Dm 755 "$so" -t "%{buildroot}/usr/lib/proteodesk"; ln -s "$(basename "$so")" "%{buildroot}/usr/lib/proteodesk/libdrmtap.so.0"; fi

%files
/usr/share/proteodesk/*
/usr/lib/proteodesk
/usr/share/proteodesk/files/proteodesk.service
/usr/share/icons/hicolor/256x256/apps/proteodesk.png
/usr/share/icons/hicolor/scalable/apps/proteodesk.svg
/usr/share/proteodesk/files/proteodesk.desktop
/usr/share/proteodesk/files/proteodesk-link.desktop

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
ln -sf /usr/share/proteodesk/proteodesk /usr/bin/proteodesk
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
    rm /usr/bin/proteodesk || true
    rmdir /usr/lib/proteodesk || true
    rmdir /usr/local/proteodesk || true
    rmdir /usr/share/proteodesk || true
    rm /usr/share/applications/proteodesk.desktop || true
    rm /usr/share/applications/proteodesk-link.desktop || true
    update-desktop-database
  ;;
  1)
    # for upgrade
    rmdir /usr/lib/proteodesk || true
    rmdir /usr/local/proteodesk || true
  ;;
esac
