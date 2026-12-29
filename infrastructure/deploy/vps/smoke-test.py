"""Signs in as a person would, then calls the Admin API. Used by the deployment test.

    python3 smoke-test.py <issuer> <api url> <email> <temporary password>
"""
import base64, hashlib, hmac, html, json, re, secrets, struct, sys, time
import urllib.error, urllib.parse, urllib.request

issuer, api, email, password = sys.argv[1:5]
REDIRECT = "http://127.0.0.1:53111/callback"


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


opener = urllib.request.build_opener(NoRedirect)


def send(url, cookies, data=None, headers=None):
    body = urllib.parse.urlencode(data).encode() if data else None
    request = urllib.request.Request(url, body, dict(headers or {}))
    if cookies:
        request.add_header("Cookie", "; ".join(f"{k}={v}" for k, v in cookies.items()))
    try:
        response = opener.open(request, timeout=30)
    except urllib.error.HTTPError as error:
        response = error
    for line in response.headers.get_all("Set-Cookie") or []:
        name, value = line.split(";", 1)[0].split("=", 1)
        cookies[name] = value
    return response.status, response.headers.get("Location"), response.read().decode()


def code_for(secret):
    digest = hmac.new(secret.encode(), struct.pack(">Q", int(time.time()) // 30), hashlib.sha1).digest()
    at = digest[-1] & 15
    return f"{(struct.unpack('>I', digest[at:at + 4])[0] & 0x7FFFFFFF) % 1_000_000:06d}"


def sign_in(state):
    cookies = {}
    verifier = secrets.token_urlsafe(48)
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().rstrip("=")
    url = f"{issuer}/protocol/openid-connect/auth?" + urllib.parse.urlencode({
        "response_type": "code", "client_id": "commerce-desktop", "redirect_uri": REDIRECT,
        "scope": "openid profile email", "state": "s", "code_challenge": challenge,
        "code_challenge_method": "S256",
    })
    data, seen = None, []
    for _ in range(12):
        status, location, page = send(url, cookies, data)
        data = None
        if location:
            if location.startswith(REDIRECT):
                code = urllib.parse.parse_qs(urllib.parse.urlparse(location).query)["code"][0]
                break
            url = urllib.parse.urljoin(url, location)
            continue
        form = re.search(r'<form[^>]*\saction="([^"]+)"', page)
        assert status == 200 and form, f"unexpected page {status}: {page[:2000]}"
        url = urllib.parse.urljoin(url, html.unescape(form.group(1)))
        hidden = {}
        for tag in re.findall(r"<input[^>]*>", page):
            attributes = dict(re.findall(r'([\w-]+)="([^"]*)"', tag))
            if attributes.get("type") == "hidden" and "name" in attributes:
                hidden[attributes["name"]] = html.unescape(attributes.get("value", ""))
        if "totpSecret" in hidden:
            state["otp"] = hidden["totpSecret"]
            seen.append("setup-otp")
            data = {**hidden, "totp": code_for(state["otp"]), "userLabel": "test"}
        elif 'name="password-new"' in page:
            seen.append("new-password")
            state["password"] = secrets.token_hex(16)
            data = {**hidden, "password-new": state["password"], "password-confirm": state["password"]}
        elif 'name="otp"' in page:
            seen.append("otp")
            data = {**hidden, "otp": code_for(state["otp"])}
        elif 'name="password"' in page:
            seen.append("password")
            data = {**hidden, "username": email, "password": state["password"]}
        else:
            raise AssertionError(f"unknown page after {seen}: {page[:2000]}")
    else:
        raise AssertionError(f"sign-in did not finish: {seen}")
    status, _, body = send(f"{issuer}/protocol/openid-connect/token", {}, {
        "grant_type": "authorization_code", "code": code, "client_id": "commerce-desktop",
        "redirect_uri": REDIRECT, "code_verifier": verifier,
    })
    assert status == 200, body
    token = json.loads(body)["access_token"]
    part = token.split(".")[1]
    claims = json.loads(base64.urlsafe_b64decode(part + "=" * (-len(part) % 4)))
    print("pages:", seen, "amr:", claims.get("amr"), "aud:", claims.get("aud"))
    return token, claims


def me(token):
    status, _, body = send(f"{api}/admin/v1/me", {}, headers={"Authorization": f"Bearer {token}"})
    print("GET /admin/v1/me:", status)
    return status, body


state = {"password": password}
token, claims = sign_in(state)
assert state.get("otp"), "a one-time code must be required"
# Right after enrolling, Keycloak may not report the second factor yet.
assert me(token)[0] == (200 if "mfa" in claims.get("amr", []) else 403)

time.sleep(31 - time.time() % 30)  # a code is accepted once
token, claims = sign_in(state)
assert "mfa" in claims["amr"], claims
assert "commerce-api" in claims["aud"], claims
status, body = me(token)
assert status == 200 and email in body, body
print("OK")
