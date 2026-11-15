"""Read an explicitly reported print file from a local Bambu printer."""

from ftplib import FTP, FTP_TLS, error_perm
from io import BytesIO
from ipaddress import IPv4Address, IPv4Network
import re
import socket
import ssl
from time import monotonic
from zipfile import ZipFile

from print_pilot.services.slicer_parser import FastGCodeParser


class BambuFTPS(FTP_TLS):
    def connect(self, host):
        self.host = host
        self.sock = self.context.wrap_socket(
            socket.create_connection((host, 990), timeout=self.timeout),
            server_hostname=host,
        )
        self.af = self.sock.family
        self.file = self.sock.makefile("r", encoding=self.encoding)
        return self.getresp()

    def ntransfercmd(self, cmd, rest=None):
        connection, size = FTP.ntransfercmd(self, cmd, rest)
        try:
            return self.context.wrap_socket(
                connection, server_hostname=self.host, session=self.sock.session,
            ), size
        except Exception:
            connection.close()
            raise


def read_reported_print(host, access_code, filename, plate_path, byte_limit):
    filename = filename.removeprefix("/sdcard/").removeprefix("/")
    if not re.fullmatch(r"(?:cache/)?[^/\\:\x00-\x1f\x7f]{1,255}\.(?:gcode|3mf)", filename, re.IGNORECASE):
        raise ValueError("Принтер не сообщил имя нарезанного файла")
    if host.lower().endswith(".local"):
        host = socket.getaddrinfo(host, None, socket.AF_INET, socket.SOCK_STREAM)[0][4][0]
    address = IPv4Address(host)
    if not any(address in IPv4Network(net) for net in ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")):
        raise ValueError("Введите локальный IP-адрес принтера")

    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    # The printer presents a self-signed certificate on its local FTPS port.
    context.check_hostname = False
    context.verify_mode = ssl.CERT_NONE
    content = BytesIO()
    deadline = monotonic() + 25

    def receive(chunk):
        if content.tell() + len(chunk) > byte_limit or monotonic() > deadline:
            raise ValueError("Превышен лимит загрузки файла с принтера")
        content.write(chunk)

    with BambuFTPS(context=context, timeout=4) as ftp:
        ftp.connect(str(address))
        ftp.login("bblp", access_code)
        ftp.prot_p()
        try:
            ftp.retrbinary(f"RETR /{filename}", receive)
        except error_perm as error:
            if not str(error).startswith("550") or "/" in filename or content.tell():
                raise
            ftp.retrbinary(f"RETR /cache/{filename}", receive)

    if filename.lower().endswith(".gcode"):
        return FastGCodeParser.parse(content)
    return parse_print_plate(content, plate_path, byte_limit)


def parse_print_plate(content, plate_path, byte_limit):
    with ZipFile(content) as archive:
        plates = [item for item in archive.infolist() if item.filename.lower().endswith(".gcode")]
        selected = [item for item in plates if item.filename == plate_path] if plate_path else plates
        if len(selected) != 1:
            raise ValueError("Загрузите G-code или нарезанный 3MF с одной напечатанной пластиной")
        with archive.open(selected[0]) as plate:
            data = plate.read(byte_limit + 1)
        if len(data) > byte_limit:
            raise ValueError("Превышен лимит размера G-code пластины")
        return FastGCodeParser.parse(data)
