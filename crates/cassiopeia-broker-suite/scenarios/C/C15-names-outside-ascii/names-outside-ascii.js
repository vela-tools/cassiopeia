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
db.entities.insertMany([
  entity('r-1', 'Room', {'größe': attribute('Number', 3), 'naïve': attribute('Text', 'yes'), name: attribute('Text', 'first')}),
  entity('r-2', 'Room', {'größe': attribute('Number', 4), 'naïve': attribute('Text', 'no'), name: attribute('Text', 'second')})
]);
