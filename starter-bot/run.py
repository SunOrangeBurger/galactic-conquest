"""Start the bot:  python run.py --token YOUR_TOKEN

Run  python run.py --help  to see every option.
"""
import sys

if sys.version_info < (3, 11):
    sys.exit("This bot needs Python 3.11 or newer. You have " + sys.version.split()[0]
             + ".\nGet a newer one from https://www.python.org/downloads/")

from starter_bot.main import main

if __name__ == "__main__":
    sys.exit(main())
