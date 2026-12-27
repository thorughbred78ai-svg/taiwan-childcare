#!/bin/sh
# taiwan-childcare API examples (local service on 127.0.0.1:8934)
curl -s 'http://127.0.0.1:8934/api/health'
curl -s 'http://127.0.0.1:8934/api/institutions?city=桃園市&kind=preschool&quasi=1&limit=5'
curl -s 'http://127.0.0.1:8934/api/institutions?kind=nursery&city=桃園市&limit=5'
curl -s 'http://127.0.0.1:8934/api/summary'
curl -s 'http://127.0.0.1:8934/api/revoked?q=桃園'
curl -s 'http://127.0.0.1:8934/api/subsidy?mode=nursery_quasi&birth_order=1&income=general'
curl -s 'http://127.0.0.1:8934/api/export.csv?city=桃園市' -o taiwan-childcare.csv
curl -s 'http://127.0.0.1:8934/ogc/collections'
curl -s 'http://127.0.0.1:8934/ogc/collections/preschool/items?limit=5'
curl -s 'http://127.0.0.1:8934/wfs?service=WFS&version=2.0.0&request=GetCapabilities'
curl -s 'http://127.0.0.1:8934/wms?service=WMS&version=1.3.0&request=GetCapabilities'
