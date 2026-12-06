FROM registry.fedoraproject.org/fedora:45

RUN dnf -y install \
        cargo \
        rust \
        gcc \
        pkgconf-pkg-config \
        gtk4-devel \
        glib2-devel \
        gdk-pixbuf2-devel \
        cairo-devel \
        pango-devel \
        graphene-devel \
    && dnf clean all

WORKDIR /src
