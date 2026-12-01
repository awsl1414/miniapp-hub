// 摘自 www.speedtest.cn js/chunk/31.8367eaa59726e7443a27.js（2026-12-02 抓取，544,995 字节），
// 反混淆后仅保留协议相关片段。行号对应本机反混淆产物，不是原 bundle 偏移。

// --- 1. 独立 WS 延迟类：新连接、onopen 发 PING <Date.now()>、3 轮取最小值、2.5s 超时 ---
              (this.wsContent = "PING "),
              (this.wsTime = 2500),
              (this.pingCount = 3),
              (this.pingTimer = null));
          }
          return (
            (t.prototype.setPingCount = function (t) {
              this.pingCount = t;
            }),
            (t.prototype.runPing = function (t, e) {
              var i = this;
              return new Promise(function (o) {
                var s = 0,
                  r = 0,
                  a = Date.now(),
                  u = [],
                  d = t.websocketUrl;
                if (1 !== t.limitNodeType) {
                  try {
                    i.ws = new WebSocket(d);
                  } catch (n) {
                    return void o({
                      delay: -1,
                      nodeInfo: t,
                      nodeIndex: e,
                      nodeId: t.id,
                    });
                  }
                  ((i.pingTimer = setTimeout(function () {
                    (i.close(),
                      o({
                        delay: -1,
                        nodeInfo: t,
                        nodeIndex: e,
                        nodeId: t.id,
                      }));
                  }, i.wsTime)),
                    (i.ws.onopen = function () {
                      (i.close(!1),
                        i.ws.send(
                          "".concat(i.wsContent, " ").concat(Date.now()),
                        ));
                    }),
                    (i.ws.onerror = function () {
                      (i.close(),
                        o({
                          delay: -1,

// --- 2. 完整 pingTest 类（浏览器 WebSocket）：onopen 发 HI，收到回显后连续发 PING，共 11 帧 ---
              for (var s = 0; s < n["length"]; s++) {
                var r = n[s];
                r && 1 === Number(r["is_cdn"])
                  ? this["runHttpPing"](e, r, s)
                  : this["runPing"](e, r, s);
              }
            }
          }),
          (e["prototype"].runPing = function (e, n, i) {
            var o = t,
              s = this;
            if (!e) {
              var r = this["mainSelf"],
                u = 0,
                d = [],
                l = [],
                c = 0,
                h = n["websocketUrl"],
                p = null;
              try {
                ((p = new WebSocket(h)), (this.wsNodeList[i]["wsObj"] = p));
              } catch (t) {
                return void this.pingError(i);
              }
              ((p["onopen"] = function () {
                p.send("HI");
              }),
                (this.wsNodeList[i].timer = setTimeout(function () {
                  var t = o;
                  "-" === r["ping"] &&
                    !e &&
                    "websocket" == r["pingType"] &&
                    0 == u &&
                    s["pingError"](i);
                }, 3e3)),
                (p["onerror"] = function () {
                  var t = o;
                  "-" === r.ping &&
                    !e &&
                    "websocket" == r["pingType"] &&
                    s["pingError"](i);
                }),
                (p["onmessage"] = function (t) {
                  var n = o;
                  if (t["data"]["includes"]("ERROR")) s["pingError"](i);
                  else if (
                    (u++,
                    s["closeAll"](i),
                    s.closeTimer(i),
                    2 == u && s["confirmNodeInfoCallback"](s["wsNodeList"][i]),
                    u <= 10 &&
                      ((c = Date["now"]()),
                      (l = a(a([], l, !0), [c], !1)),
                      p["send"]("PING "["concat"](c))),
                    11 === u)
                  ) {
                    if ("websocket" !== r.pingType) return;
                    if ("-" === r["ping"] && !e) {
                      ((l = a(a([], l, !0), [Date.now()], !1)),
                        (d = s["numberUtil"]["convertPing"](l)),
                        (r["pingTimeList"] = l),
                        (r["ping"] = Math["round"](
                          s["numberUtil"]["getIqm"](d),
                        )),
                        (r["delayList"] = a([], d, !0)));
                      var h = s["numberUtil"]["convertJitter"](d),
                        f = h["jitterList"],
                        w = h["jitter"];
                      ((r["jitter_a"] = a([], f, !0)),
                        (r["jitter"] = w),
                        r["pingCallback"](+r.ping, +r["jitter"], r.loss),
                        setTimeout(function () {
                          var t = n;
                          r["speed"](
                            r["downloadExecutingState"] ? "download" : "upload",
                          );
                        }, r["downloadWait"]));
                    }
                  }
                }));

// --- 3. 同一逻辑的小程序分支（wx.connectSocket）：证明小程序使用相同 PING 回显协议 ---
        })(),
        s = (function () {
          function i() {
            ((this.ws = null),
              (this.wsContent = "PING "),
              (this.wsTime = 2500),
              (this.pingCount = 3),
              (this.pingTimer = null));
          }
          return (
            (i.prototype.setPingCount = function (t) {
              this.pingCount = t;
            }),
            (i.prototype.runPing = function (i, o) {
              var s = this;
              return new Promise(function (r) {
                return t(s, void 0, void 0, function () {
                  var t,
                    s,
                    a,
                    u,
                    d,
                    l = this;
                  return e(this, function (e) {
                    ((t = 0),
                      (s = 0),
                      (a = Date.now()),
                      (u = []),
                      (d = i.websocketUrl));
                    try {
                      this.ws = tt.connectSocket({
                        url: d,
                      });
                    } catch (t) {
                      return (
                        r({
                          delay: -1,
                          nodeInfo: i,
                          nodeIndex: o,
                          nodeId: i.id,
                        }),
                        [2]
                      );
                    }
                    return (
                      (this.pingTimer = setTimeout(function () {
                        (l.close(),
                          r({
                            delay: -1,
                            nodeInfo: i,
                            nodeIndex: o,
                            nodeId: i.id,
                          }));
                      }, this.wsTime)),
                      this.ws.onOpen(function () {
                        (l.close(!1),
                          l.ws.send({
                            data: ""
                              .concat(l.wsContent, " ")
                              .concat(Date.now()),
                          }));
                      }),
                      this.ws.onError(function () {
                        (l.close(),
                          r({
                            delay: -1,
                            nodeInfo: i,
                            nodeIndex: o,
                            nodeId: i.id,
                          }));
                      }),
                      this.ws.onMessage(function (e) {
                        if (((s = Date.now()), e.data.includes("ERROR")))
                          return (
                            l.close(),

// --- 4. 测速期间复用的 busyPing 长连接：startSend 发 "PING <ts>"，startReceive 以收帧时间减发送时间记 RTT ---
            return this["receiveList"];
          }),
          (e.prototype["getBusyDownDelayList"] = function () {
            return this.busyDownDelayList;
          }),
          (e["prototype"]["getBusyUpDelayList"] = function () {
            return this["busyUpDelayList"];
          }),
          (e["prototype"]["getSplitContent"] = function () {
            return this["splitContent"];
          }),
          (e["prototype"]["getSplitIndex"] = function () {
            return this["splitIndex"];
          }),
          (e["prototype"]["setSelf"] = function (e) {
            this["self"] = e;
          }),
          (e.prototype.setLink = function (e) {
            this["link"] = e;
          }),
          (e.prototype["startConnect"] = function () {
            try {
              this.wsCase = new WebSocket(this.link);
            } catch (t) {}
          }),
          (e["prototype"]["startSend"] = function (e) {
            var n = t;
            if (
              (void 0 === e && (e = ""),
              this.wsCase && 1 === this["wsCase"]["readyState"])
            ) {
              var i = new Date()["getTime"]();
              e
                ? (this["splitIndex"] = this["sendList"]["length"])
                : (this.wsCase["send"](e || this["sendTContent"] + i),
                  (this["sendList"] = a(a([], this.sendList, !0), [i], !1)),
                  (this["sendList"]["length"] > this["splitIndex"] &&
                    this["splitIndex"] > -1) ||
                  (!this["self"]["downloadExecutingState"] &&
                    this.self.uploadExecutingState)
                    ? (this["upSendList"] = a(
                        a([], this["upSendList"], !0),
                        [i],
                        !1,
                      ))
                    : (this["downSendList"] = a(
                        a([], this.downSendList, !0),
                        [i],
                        !1,
                      )));
            }
          }),
          (e.prototype["startReceive"] = function () {
            var e = t,
              n = this;
            this.wsCase &&
              (this["wsCase"]["onmessage"] = function (t) {
                var i = e;
                if (!t["data"]["includes"]("ERROR") && n["wsCase"]) {
                  var o = new Date()["getTime"]();
                  n["receiveList"] = a(a([], n["receiveList"], !0), [o], !1);
                  var s = n.receiveList["length"] - 1;
                  if (
                    ((n["busyDelayList"] = a(
                      a([], n["busyDelayList"], !0),
                      [n["receiveList"][s] - n["sendList"][s]],
                      !1,
                    )),
                    (n.receiveList["length"] > n["splitIndex"] &&
                      n.splitIndex > -1) ||
                      (!n["self"].downloadExecutingState &&
                        n["self"]["uploadExecutingState"]))
                  )
                    return (
                      (n["upReceiveList"] = a(
                        a([], n.upReceiveList, !0),
                        [o],
                        !1,
                      )),
                      void (n.busyUpDelayList = a(
                        a([], n["busyUpDelayList"], !0),
                        [n.busyDelayList["slice"](-1)[0]],
                        !1,
                      ))
                    );
                  ((n.downReceiveList = a(
                    a([], n["downReceiveList"], !0),
                    [o],
                    !1,
                  )),
                    (n["busyDownDelayList"] = a(
                      a([], n["busyDownDelayList"], !0),
                      [n.busyDelayList["slice"](-1)[0]],
                      !1,
                    )));
                } else n["closeWs"]();
              });
          }),
          (e.prototype["closeWs"] = function () {
            var e = t;
            this["wsCase"] &&
              (this["wsCase"]["close"](), (this["wsCase"] = null));
          }),
          (e["prototype"]["listenWsError"] = function () {
            var e = t,
              n = this;
            this["wsCase"] &&
              (this["wsCase"]["onerror"] = function () {
                var t = e;
                ((n["wsError"] = !0), (n["wsCase"] = null));
              });
          }),
          (e["prototype"]["initBusy"] = function () {
            var e = t;
            ((this["link"] = ""),
              (this.wsCase = null),
              (this.sendList = []),
              (this["receiveList"] = []),
              (this["downSendList"] = []),
              (this["upSendList"] = []),
              (this["downReceiveList"] = []),
              (this["upReceiveList"] = []),
              (this["busyDelayList"] = []),
              (this["busyDownDelayList"] = []),
              (this["busyUpDelayList"] = []),
              (this["splitIndex"] = -1),
              (this["wsError"] = !1));
          }),
          e
        );
      })();
      function z() {
        var t = [
          "35REpkGi",
          "getReceiveList",
          "send",

// --- 5. 吞吐仍走 HTTP：downloadProtocol/uploadProtocol 固定为 http，默认 4 并发 ---
              (this["workerCount"] = 0),
              (this.preTime = 0),
              (this["preBytesTransferred"] = 0),
              (this.instants = []),
              (this.instantIntervals = []),
              (this["ipv6"] = ""),
              (this["ipv4"] = ""),
              (this["workTime"] = 100),
              (this["downloadProtocol"] = "http"),
              (this["uploadProtocol"] = "http"),
              (this["shortTest"] = 0),
              (this["preNetwork"] = 2),
              (this["skipUpload"] = !1),
              (this.normalEndSpeed = !0),
              (this["exception"] = 0),
              (this.nodeFailCount = {}),
              (this["cdnSimulating"] = !1),
              (this["cdnSimBaseSpeed"] = 0),
              (this["cdnLastRealSpeed"] = 0),
              (this["cdnCapHitTs"] = 0),
              (this.uploadBlob = null),
              (this["judgeUploadBlob"] = null),
              (this["phoneVersion"] = v["judgeTag"]()),
              (this["byteNum"] = 1e3),
              (this["downloadResultStatus"] = dt["avg"]),
              (this["uploadResultStatus"] = dt["avg"]),
              (this["filterNodesBool"] = !0),
              (this["downloadTime"] = 15e3),
              (this["uploadTime"] = 15e3),
              (this["downloadExecutingState"] = !0),
              (this["uploadExecutingState"] = !0),
              (this["cfgDownloadExecutingState"] = !0),
              (this["cfgUploadExecutingState"] = !0),
              (this["speedStatus"] = ht.init),

// --- 6. 下载/上传实际请求构造：GET /download?size=<1e8> 与 POST /upload ---
              if (!gt && this["xhr"][n]) {
                if (e === "download") {
                  ((this.downloadAllCount = this["downloadAllCount"] + 1),
                    (this.xhr[n].onprogress = this["progress"]),
                    (this["xhr"][n].onload = function () {}),
                    (this["xhr"][n]["onloadend"] = function () {
                      var t = u;
                      (d["clearItemRequests"](n),
                        d["testStream"](e, n, i, o, s));
                    }),
                    (this["xhr"][n]["ontimeout"] = function () {
                      var t = u;
                      (d["clearItemRequests"](n),
                        (d["downloadErrorCount"] =
                          d["downloadErrorCount"] + 1));
                    }));
                  var l = this.isCdnNode(s)
                    ? this["buildCdnDownloadUrl"](s)
                    : ""
                        ["concat"](i, "?size=")
                        ["concat"](this["downloadFileSize"], "&r=")
                        ["concat"](Math["random"]());
                  (this["xhr"][n]["open"]("GET", l, !0),
                    this["xhr"][n].send(),
                    (this.xhrRequestList = a(
                      a([], this["xhrRequestList"], !0),
                      [this.xhr[n]],
                      !1,
                    )));
                }
                e === "upload" &&
                  ((this.xhr[n]["upload"].onprogress = this.progress),
                  (this["xhr"][n]["onloadend"] = function () {
                    var t = u;
                    (d["clearItemRequests"](n), d["testStream"](e, n, i, o, s));
                  }),
                  this["xhr"][n]["open"](
                    "POST",
                    o + "?r=" + Math["random"](),
                    !0,
                  ),
                  this["xhr"][n]["setRequestHeader"](
                    "Content-Type",
                    "application/octet-stream",
                  ),
                  this.xhr[n]["send"](this["uploadBlob"]),
                  (this["xhrRequestList"] = a(
                    a([], this.xhrRequestList, !0),
                    [this["xhr"][n]],
                    !1,
                  )));
              }
            }),
            (e.prototype["judgeUploadProgress"] = function (t) {
              var e = this;
              return new Promise(function (n, i) {
                var o = ut;
                try {
                  var s = new XMLHttpRequest(),
                    r = !1,
                    a = setTimeout(function () {
                      n(!r);
                    }, 500);
                  ((s.upload["onprogress"] = function (t) {
                    ((r = !0), clearTimeout(a), n(!1));
                  }),
                    s["open"]("POST", t + "?r=" + Math["random"](), !0),
                    s.setRequestHeader(
                      "Content-Type",
                      "application/octet-stream",
                    ),
                    s["send"](e["judgeUploadBlob"]));
                } catch (t) {
                  n(!0);
                }
              });

// --- 7. 协议常量：sendTContent="PING "，splitContent="endDownload" ---
          var t = W;
          ((this["self"] = null),
            (this["link"] = ""),
            (this["wsCase"] = null),
            (this["sendTContent"] = "PING "),
            (this["splitContent"] = "endDownload"),
            (this.sendList = []),
            (this["receiveList"] = []),
            (this["downSendList"] = []),
            (this.upSendList = []),
            (this.downReceiveList = []),
            (this.upReceiveList = []),
            (this.busyDelayList = []),
