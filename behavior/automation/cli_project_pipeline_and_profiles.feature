@automation
Feature: Command-Line Project Authoring, Custom Machine and Post Profiles, and CAM Pipeline Verification
  As a CNC Machinist
  I want to create and maintain projects, share keep-out regions, manage custom machine and post-processor profiles, and run filtered toolpath generation, advisor fixes, reach checks, and G-code verification from the command-line
  So that automated CAM pipelines and shop profile management are reliable, repeatable, and script-safe

  Scenario: Command-line project creation, property updates, machine swaps, shared keep-outs, and canonical saves persist accurately
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I create 3D and pure-2D projects, update project properties, preview and apply machine swaps, manage project models, and save canonically via the command-line
    And I author, edit, link, unlink, apply to setup, and remove shared keep-out regions via the command-line
    Then command-line project management, machine swap workflows, shared keep-out regions, and canonical saves persist cleanly

  Scenario: Command-line custom post-processor and machine profiles clone, edit, export, import, and protect built-in definitions
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I manage custom post-processor profiles through clone, edit, export, import, inspect, and delete commands via the command-line
    And I manage custom machine-definition profiles through clone, edit, export, import, inspect, and delete commands via the command-line
    Then custom post-processor and machine profiles round-trip cleanly in human-readable and structured output while built-in profiles remain read-only

  Scenario: Command-line filtered toolpath generation, CL-data export, machinability advisor fixes, reach checks, and standalone G-code verification options work cleanly
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run filtered command-line toolpath generation with CL-data export and inspect CAD and mesh files in metric and imperial units
    And I run command-line machinability advisor checks and auto-fixes, cutter reach analysis, and standalone G-code verification across stock shapes and tool overrides
    Then filtered generation exports valid CL-data, the machinability advisor detects and fixes aggressive cuts, reach analysis reports cutter limits, and G-code verification succeeds across stock and tool options

  Scenario: Command-line project validation, stock simulation metrology and ray probes, G-code builds, CAD reloads, and portable bundle round-trips succeed
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line project validation with toolpath generation and cutting physics in human-readable and structured output
    And I run command-line stock simulations with ray probes, smooth preview, surface finish, cumulative multi-setup carryover, G-code builds, CAD reloads, and portable bundle archives
    Then command-line validation, simulation metrology, filtered and carryover G-code builds, associative CAD reloads, and portable bundle round-trips all report valid results
