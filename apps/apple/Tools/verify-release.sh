#!/bin/bash
set -eu

# Archives must name the hosted API explicitly. Reject local development URLs.
url=${LUMINA_API_URL:-}
pattern='^https://([[:alnum:]]([[:alnum:]-]*[[:alnum:]])?\.)+[[:alpha:]]([[:alnum:]-]*[[:alnum:]])?(:[0-9]+)?/api/v1$'
shopt -s nocasematch
if [[ ! $url =~ $pattern || $url =~ \.localhost(:[0-9]+)?/ || $url != */api/v1 ]]; then
    echo 'error: Set LUMINA_API_URL to a hosted HTTPS address ending in /api/v1 for Release.' >&2
    exit 1
fi
