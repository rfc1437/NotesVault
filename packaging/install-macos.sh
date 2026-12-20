#!/bin/bash
# Install or update Notes Vault on this Mac from the release build:
#
#   packaging/install-macos.sh
#
# The app bundle release-macos.sh makes (same build, so after packaging this compiles nothing),
# with an ad-hoc signature, put into ~/Applications in place of an older one. No disk image,
# no Developer ID, no notarization: nothing waits for Apple. The app runs on this Mac only.
#
# Optional environment:
#   INSTALL_DIR  install into this folder in place of ~/Applications.
set -euo pipefail
# (given on the command line, so they come before what `.env` says)
SIGN_IDENTITY=- NOTARY_PROFILE="" INSTALL_DIR="${INSTALL_DIR:-$HOME/Applications}" \
    exec "$(dirname "$0")/release-macos.sh"
