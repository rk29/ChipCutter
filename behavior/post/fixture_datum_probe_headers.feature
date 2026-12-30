@post @gcode @setups
Feature: Modular Fixture-Plate Datum and Probe-Macro G-Code Headers
  As a CNC Machinist
  I want posted GRBL and LinuxCNC G-code headers for modular fixture plates to report exact datum-pin WCS offsets, extended work offsets, and opt-in probe-datum comment blocks
  So that shop-floor probing matches the CAM setup zero without manual math

  Scenario: Posting a modular fixture-plate setup anchored to a datum pin under GRBL emits WCS zero and probe-datum comments
    Given a setup with a 3D part model mounted on a modular fixture plate with a named reference dowel pin
    And the fixture-plate setup uses the grbl post-processor with WCS anchored to the datum pin and probe-datum comments enabled
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the posted G-code header reports WCS zero at the datum pin
    And the posted G-code emits a grbl probe-datum comment block with G38.2 and G10 L20 P1

  Scenario: Posting a modular fixture-plate setup offset from a datum pin under GRBL reports exact randomized XY offset callouts
    Given a variable "dx" with an arbitrary value between 6.0 and 18.0
    And a variable "dy" with an arbitrary value between 6.0 and 18.0 that is not equal to $dx
    And a setup with a 3D part model mounted on a modular fixture plate with a named reference dowel pin
    And the fixture-plate setup uses the grbl post-processor offset by $dx mm in X and $dy mm in Y from the datum pin with probe-datum comments enabled
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the posted G-code header reports a datum-pin WCS offset of $dx mm in X and $dy mm in Y
    And the posted G-code emits a grbl probe-datum comment block with G38.2 and G10 L20 P1

  Scenario: Posting a modular fixture-plate setup under LinuxCNC with extended work offset G59.1 emits extended WCS and probe-datum comments
    Given a setup with a 3D part model mounted on a modular fixture plate with a named reference dowel pin
    And the fixture-plate setup uses the linuxcnc post-processor with extended work offset G59.1 and probe-datum comments enabled
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the posted G-code selects extended work offset G59.1
    And the posted G-code emits a linuxcnc probe-datum comment block with G38.2 and G10 L20 P7

  Scenario: Posting a modular fixture-plate setup with probe-datum comments disabled omits the probe-datum comment block
    Given a setup with a 3D part model mounted on a modular fixture plate with a named reference dowel pin
    And the fixture-plate setup uses the grbl post-processor with WCS anchored to the datum pin and probe-datum comments disabled
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the posted G-code header reports WCS zero at the datum pin
    And the posted G-code omits the probe-datum comment block
    And the posted G-code emits linear cutting moves
