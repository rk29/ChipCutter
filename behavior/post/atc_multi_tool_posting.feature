@machines @post @gcode
Feature: ATC Multi-Tool G-Code Posting
  As a CNC Machinist
  I want posted G-code for an ATC-capable machine to emit tool-change sequences whenever the active tool changes
  So that the machine loads the correct cutter for each operation

  Scenario: Posting a multi-tool setup for an ATC-capable machine emits tool-change sequences for each tool transition
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a target machine of class atc-capable
    And a setup containing generated operations that use distinct tools
    When I post G-code for the setup
    Then the posted G-code emits a valid ATC tool-change sequence referencing each generated tool number whenever the active tool changes
