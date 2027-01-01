"""Print how many Notes pages with an id a vault database holds."""

import sqlite3
import sys
from pathlib import Path


def count_pages(database: Path, page_id: str) -> int:
    """Count the pages with one id.

    Parameters
    ----------
    database : Path
        The database file, which is opened without write access.
    page_id : str
        The id of the page.

    Returns
    -------
    int
        1 when the page exists, otherwise 0.
    """
    with sqlite3.connect(f"{database.resolve().as_uri()}?mode=ro", uri=True) as connection:
        row = connection.execute("SELECT count(*) FROM notes_pages WHERE id = ?", (page_id,))
        return int(row.fetchone()[0])


if __name__ == "__main__":
    print(count_pages(Path(sys.argv[1]), sys.argv[2]))
