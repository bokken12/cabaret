Session, sign-in and notice cookies were given without `Secure`, so a browser that had signed in over HTTPS would also send its session over plain HTTP.

The server speaks HTTP itself and had no way to know it is behind HTTPS. It now takes `X-Forwarded-Proto: https` from the proxy as saying so. Without it cookies are as before, since browsers may refuse a `Secure` one over plain HTTP, as on localhost. Anyone reaching the server directly can send the header, but only makes their own cookies stricter.

To check on deploying: that the proxy in front sends this header.

joel: if it aint broke, don't fix it?