#!/bin/sh
# Says which version this commit is: 3.0 and how many commits came since 3.0.0,
# of which 222 were before it. Without git it's 3.0.0.
commits=$(git -C "$(dirname "$0")" rev-list --count HEAD 2>/dev/null)
echo "3.0.$((${commits:-222} - 222))"
