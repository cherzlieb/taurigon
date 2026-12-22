# PHP-FPM-Image von Taurigon: offizielles Image plus gängige Erweiterungen
# und Composer. Wird lokal gebaut (siehe web/catalog.rs, `php_image`).
ARG PHP_VERSION

FROM docker.io/library/composer:2 AS composer

FROM docker.io/library/php:${PHP_VERSION}-fpm-alpine
ARG PHP_VERSION
# Composer läuft per `exec` als root (rootless = eigener Benutzer am Host).
ENV COMPOSER_ALLOW_SUPERUSER=1
# phpredis kommt als Quellpaket (PHP 8.6 bringt kein `pecl` mehr mit), mit
# fester Version und Prüfsumme. 8.6 braucht die Vorabversion 6.4.0: 6.3.0
# lässt sich dort nicht kompilieren.
RUN set -eux; \
    case "$PHP_VERSION" in \
      8.2|8.3|8.4|8.5) redis=6.3.0; \
        sha=0d5141f634bd1db6c1ddcda053d25ecf2c4fc1c395430d534fd3f8d51dd7f0b5 ;; \
      *) redis=6.4.0RC3; \
        sha=c5d77fdc847ace8168e5aa6167257d0c5fd0e4eda12c27477733f1548fd98b92 ;; \
    esac; \
    apk add --no-cache git unzip \
        freetype icu-libs libjpeg-turbo libpng libpq libwebp libwebpdemux libwebpmux \
        libzip oniguruma; \
    apk add --no-cache --virtual .build-deps $PHPIZE_DEPS \
        freetype-dev icu-dev libjpeg-turbo-dev libpng-dev libwebp-dev libzip-dev \
        linux-headers oniguruma-dev postgresql-dev; \
    docker-php-ext-configure gd --with-freetype --with-jpeg --with-webp; \
    wanted="bcmath exif gd intl mbstring mysqli pcntl pdo_mysql pdo_pgsql pgsql zip"; \
    missing=""; \
    for ext in $wanted; do php -m | grep -qix "$ext" || missing="$missing $ext"; done; \
    docker-php-source extract; \
    curl -fsSL -o /tmp/redis.tgz "https://pecl.php.net/get/redis-$redis.tgz"; \
    echo "$sha  /tmp/redis.tgz" | sha256sum -c -; \
    mkdir /usr/src/php/ext/redis; \
    tar -xzf /tmp/redis.tgz -C /usr/src/php/ext/redis --strip-components=1 "redis-$redis"; \
    rm /tmp/redis.tgz; \
    docker-php-ext-install -j"$(nproc)" $missing redis; \
    docker-php-source delete; \
    apk del .build-deps; \
    for ext in $wanted redis; do php -m | grep -ix "$ext"; done
COPY --from=composer /usr/bin/composer /usr/local/bin/composer
