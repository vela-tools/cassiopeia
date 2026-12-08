function attribute(type, value, metadata) {
  var stored = {type: type, value: value, creDate: NOW, modDate: NOW, mdNames: metadata ? Object.keys(metadata) : []};
  if (metadata) {
    stored.md = metadata;
  }
  return stored;
}
function entity(id, type, attrs, more) {
  var stored = {_id: {id: id, type: type, servicePath: '/'}, attrNames: Object.keys(attrs), attrs: attrs, creDate: NOW, modDate: NOW, lastCorrelator: 'broker-suite'};
  Object.keys(more || {}).forEach(function (name) { stored[name] = more[name]; });
  return stored;
}
function zone(number, type, value, metadata) {
  return entity('Zone-' + number, 'Zone', {location: attribute(type, value, metadata)});
}
db.entities.insertMany([
  zone(8, 'geo:json', {type: 'Point', coordinates: [-3.6823, 40.4215]}, {ignoreType: {type: 'Boolean', value: true}}),
  zone(9, 'geo:json', {type: 'Feature', geometry: {type: 'Point', coordinates: [-3.6823, 40.4215]}, properties: {}}, {ignoreType: {type: 'Boolean', value: true}}),
  zone(10, 'geo:json', {type: 'FeatureCollection', features: [{type: 'Feature', geometry: {type: 'Point', coordinates: [-3.6823, 40.4215]}, properties: {}}]}, {ignoreType: {type: 'Boolean', value: true}}),
  zone(11, 'geo:point', '40.4238'),
  zone(12, 'geo:point', 'abc, def'),
  zone(13, 'geo:point', '91, 0'),
  zone(14, 'geo:point', '0, 181'),
  zone(15, 'geo:point', 5),
  zone(16, 'geo:line', ['40.0, -3.0']),
  zone(17, 'geo:polygon', ['40.0, -3.0', '41.0, -3.0', '40.0, -3.0']),
  zone(18, 'geo:polygon', ['40.0, -3.0', '41.0, -3.0', '41.0, -4.0', '40.0, -4.0']),
  zone(19, 'geo:box', ['40.0, -3.0', '41.0, -4.0', '42.0, -5.0']),
  zone(20, 'geo:box', ['40.0, -3.0', '40.0, -4.0']),
  zone(21, 'geo:json', {type: 'GeometryCollection', geometries: []}),
  zone(22, 'geo:json', {type: 'FeatureCollection', features: [{type: 'Feature', geometry: {type: 'Point', coordinates: [-3.6823, 40.4215]}, properties: {}}, {type: 'Feature', geometry: {type: 'Point', coordinates: [-3.6823, 40.4215]}, properties: {}}]}, {ignoreType: {type: 'Boolean', value: true}}),
  zone(23, 'geo:json', 'text'),
  zone(24, 'geo:json', null)
]);
