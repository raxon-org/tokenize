#!/bin/sh
docker-compose up -d --build
docker exec -it docker-tokenize-core /bin/bash
