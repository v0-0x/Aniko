#!/bin/sh
# Says which version this commit is, or the one after that many commits: 4.0
# and how many came since 4.0.0, or 3.0 and how many since 3.0.0 before that.
# Without git it's 4.0.0.
four=636 three=222
commits=${1:-$(git -C "$(dirname "$0")" rev-list --count HEAD 2>/dev/null)}
commits=${commits:-$four}
if [ "$commits" -ge $four ]; then
    echo "4.0.$((commits - four))"
else
    echo "3.0.$((commits - three))"
fi
