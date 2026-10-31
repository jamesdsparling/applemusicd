self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.applemusicd;
  packages = self.packages.${pkgs.stdenv.hostPlatform.system};
  schema = builtins.readFile ../crates/gtk/data/dev.applemusicd.Player.gschema.xml;
  keys = map builtins.head (
    builtins.filter builtins.isList (builtins.split ''<key name="([^"]+)"'' schema)
  );
  unknown = builtins.filter (k: !builtins.elem k keys) (builtins.attrNames cfg.settings);
in
{
  options.programs.applemusicd = {
    enable = lib.mkEnableOption "the applemusicd daemon and the applemusic-gtk app";

    package = lib.mkOption {
      type = lib.types.package;
      default = packages.applemusicd;
      defaultText = lib.literalExpression "applemusicd.packages.\${system}.applemusicd";
      description = "The daemon package.";
    };

    gtkPackage = lib.mkOption {
      type = lib.types.package;
      default = packages.applemusic-gtk;
      defaultText = lib.literalExpression "applemusicd.packages.\${system}.applemusic-gtk";
      description = "The GTK app package (also provides amctl).";
    };

    settings = lib.mkOption {
      type =
        with lib.types;
        attrsOf (oneOf [
          bool
          int
          str
        ]);
      default = { };
      example = {
        album-favourites = true;
        large-art = true;
        search-scope = "library";
      };
      description = ''
        Settings of the GTK app (keys of the dev.applemusicd.Player GSettings schema), written to dconf on every
        activation. Changes made in the app last until the next activation.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = unknown == [ ];
        message = "programs.applemusicd.settings: unknown keys ${toString unknown}; valid keys: ${toString keys}";
      }
    ];

    home.packages = [ cfg.gtkPackage ];

    systemd.user.services.applemusicd = {
      Unit = {
        Description = "Apple Music player daemon";
        PartOf = [ "graphical-session.target" ];
        After = [ "graphical-session.target" ];
      };
      Service = {
        ExecStart = lib.getExe cfg.package;
        Restart = "on-failure";
        RestartSec = 5;
      };
      Install.WantedBy = [ "graphical-session.target" ];
    };

    dconf.settings = lib.mkIf (cfg.settings != { }) { "dev/applemusicd/Player" = cfg.settings; };
  };
}
