#!/bin/sh
# a real reinstall: remove the container, rebuild the image without the cache, start it again
docker-compose down
docker-compose build --no-cache
docker-compose up -d
docker exec -it docker-tokenize-core /bin/bash
