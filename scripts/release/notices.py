"""Carry the project's license, attribution and Tao notices in every desktop package."""
from pathlib import Path
import shutil
import stat


ROOT = Path(__file__).resolve().parents[2]
FILES = {
    "LICENSE": ROOT / "LICENSE",
    "NOTICE": ROOT / "NOTICE",
    "TAO-LICENSE": ROOT / "src-tauri/vendor/tao/LICENSE",
    "TAO-NOTICE.txt": ROOT / "src-tauri/resources/TAO-NOTICE.txt",
}


def stage_notices(resource_root):
    """The slim AppImage is assembled separately from Tauri's other installers."""
    directory = resource_root / "licenses"
    directory.mkdir(parents=True)
    for name, source in FILES.items():
        shutil.copyfile(source, directory / name)


def _check_type(path, expected):
    info = path.lstat()
    if not expected(info.st_mode) or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
        raise ValueError("Invalid or linked application notice entry")


def verify_notices(resource_root):
    """Reject missing, modified or unexpected notices without logging extracted paths."""
    directory = resource_root / "licenses"
    try:
        _check_type(directory, stat.S_ISDIR)
        if {path.name for path in directory.iterdir()} != FILES.keys():
            raise ValueError("Missing or unexpected application notices")
        for name, source in FILES.items():
            packaged = directory / name
            _check_type(packaged, stat.S_ISREG)
            if packaged.stat().st_size != source.stat().st_size or packaged.read_bytes() != source.read_bytes():
                raise ValueError(f"Incorrect application notice: {name}")
    except OSError:
        raise ValueError("Missing or unreadable application notices") from None
