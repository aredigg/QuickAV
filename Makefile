# QuickAV — build and install (decisions Q-PKG-1, -7, -8, -11).
#
#   ./configure            check the system, choose locations (see ./configure --help)
#   make                   build the release programs
#   make check             run the server tests
#   make install           install, create the user `quickav`, enable and start the service
#   make uninstall         the opposite of install; KEEP_DATA=1 keeps configuration,
#                          database, logs and the user
#
# DESTDIR=/stage installs into a staging folder only (for packages): no user, no service.
# Written for both BSD make and GNU make: the work is done by scripts in scripts/.

all: build/config.sh
	sh scripts/build.sh

check: build/config.sh
	sh scripts/build.sh check

install: build/config.sh
	DESTDIR="$(DESTDIR)" sh scripts/install.sh install

uninstall: build/config.sh
	DESTDIR="$(DESTDIR)" KEEP_DATA="$(KEEP_DATA)" sh scripts/install.sh uninstall

clean:
	rm -rf build server/target

build/config.sh:
	@echo "Run ./configure first."; exit 1

.PHONY: all check install uninstall clean
