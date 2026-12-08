var second = 1796119379;
var stored = {'a-1': 0.0379975, 'a-2': 0.0379985, 'a-3': 0.0379995, 'a-4': 0.0380005, 'b-1': 0.8369995, 'b-2': 0.8370005, 'b-3': 0.8370015, 'b-4': 0.8370025, 'b-5': 0.8380005};
db.entities.insertMany(Object.keys(stored).map(function (id) {
  var t = D(second + stored[id]);
  return {_id: {id: id, type: 'Probe', servicePath: '/'}, attrNames: ['level'], attrs: {level: {type: 'Text', value: 'x', creDate: t, modDate: t, mdNames: []}}, creDate: t, modDate: t, lastCorrelator: 'broker-suite'};
}));
