FROM --platform=$BUILDPLATFORM nginxinc/nginx-unprivileged:1.29-alpine@sha256:0c79d56aee561a1d81c63f00eee5fb5fe29279560cdc55e91425133104c7fbe6 AS render
COPY llms.txt /tmp/llms.in
COPY site/render-llms-txt.sh /tmp/render-llms-txt.sh
RUN /bin/sh /tmp/render-llms-txt.sh /tmp/llms.in /tmp/llms.txt

FROM nginxinc/nginx-unprivileged:1.29-alpine@sha256:0c79d56aee561a1d81c63f00eee5fb5fe29279560cdc55e91425133104c7fbe6
COPY --chown=101:101 --chmod=0444 site/default.conf /etc/nginx/conf.d/default.conf
COPY --chown=101:101 --chmod=0444 site/index.html /usr/share/nginx/html/index.html
COPY --chmod=a=rX site/docs/index.html /usr/share/nginx/html/docs/
COPY --chown=101:101 --chmod=0444 site/styles.css /usr/share/nginx/html/styles.css
COPY --chown=101:101 --chmod=0444 site/home.css site/home.js /usr/share/nginx/html/
COPY --chown=101:101 --chmod=0444 site/favicon.svg /usr/share/nginx/html/favicon.svg
COPY --chown=101:101 --chmod=0444 site/share.jpg /usr/share/nginx/html/share.jpg
COPY --from=render --chown=101:101 --chmod=0444 /tmp/llms.txt /usr/share/nginx/html/llms.txt
COPY --chmod=a=rX site/assets /usr/share/nginx/html/assets/
COPY --chmod=a=rX site/fonts/*.woff2 site/fonts/OFL.txt /usr/share/nginx/html/fonts/
