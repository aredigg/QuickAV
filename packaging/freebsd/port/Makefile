# FreeBSD port of QuickAV for building packages on your own machines (decision Q-PKG-13).
# It builds the local checkout (QUICKAV_SRC, default: this repository) with QuickAV's own
# ./configure, make and `make install DESTDIR`. QuickAV does not publish this port.
#
#   cd packaging/freebsd/port && make package     # or: make install clean
#
# Needs the ports framework (Mk/, Templates/, Keywords/) in /usr/ports.

PORTNAME=	quickav
DISTVERSION=	0.5.0
CATEGORIES=	multimedia net
DISTFILES=	# built from the local checkout

MAINTAINER=	nobody@localhost
COMMENT=	Quick and easy media server for MPEG-4 video and music
WWW=		https://github.com/aredigg/QuickAV

# No LICENSE: QuickAV has not chosen one yet (the framework would ask interactively).

BUILD_DEPENDS=	cargo:lang/rust \
		pkgconf:devel/pkgconf
LIB_DEPENDS=	libsqlite3.so:databases/sqlite3

QUICKAV_SRC?=	${.CURDIR}/../../..
NO_CHECKSUM=	yes
# cargo downloads the crates while building (local use only).
MAKE_ENV+=	HOME=${WRKDIR}

SUB_FILES=	pkg-message

do-extract:
	@${MKDIR} ${WRKSRC}
	@cd ${QUICKAV_SRC} && ${TAR} -cf - --exclude ./server/target --exclude ./.git \
		--exclude ./clients --exclude ./build \
		--exclude ./packaging/freebsd/port/work \
		--exclude ./packaging/alpine/apk/src --exclude ./packaging/alpine/apk/pkg \
		. | ${TAR} -xf - -C ${WRKSRC}

do-configure:
	@cd ${WRKSRC} && ${SETENV} ${MAKE_ENV} ./configure --prefix=${PREFIX}

do-build:
	@cd ${WRKSRC} && ${SETENV} ${MAKE_ENV} ${MAKE_CMD}

do-install:
	@cd ${WRKSRC} && ${SETENV} ${MAKE_ENV} ${MAKE_CMD} install DESTDIR=${STAGEDIR}
	@${MV} ${STAGEDIR}${PREFIX}/etc/quickav/quickavd.json \
		${STAGEDIR}${PREFIX}/etc/quickav/quickavd.json.sample
	@${MKDIR} ${STAGEDIR}/var/db/quickav/media ${STAGEDIR}/var/log/quickav

.include <bsd.port.mk>
