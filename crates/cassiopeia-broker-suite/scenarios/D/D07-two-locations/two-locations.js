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
db.entities.insertOne(entity('p-1', 'Place', {
  location: attribute('geo:point', '40.4238, -3.7122'),
  origin: attribute('geo:point', '41.3874, 2.1686')
}, {location: {attrName: 'location', coords: {type: 'Point', coordinates: [-3.7122, 40.4238]}}}));
