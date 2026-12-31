@machines @post
Feature: Machine Preamble Overrides and Unambiguous Portable Profile References
  As a CNC Machinist
  I want machine definitions to display and override preamble and postamble G-code safely, warn on divergence when switching post-processors, enforce strict separation between preset identifiers and external profile file references across TOML, CLI, and MCP, and preserve transitive machine and post-processor links in portable project folders and chipz archives
  So that custom shop setups post predictable G-code across workstations without silent fallback or ambiguous configuration

  @ignore
  Scenario: Inspecting a built-in machine definition displays effective preamble and postamble inherited from its default post-processor
    Given a built-in read-only machine profile
    When I inspect the effective preamble and postamble of the machine profile
    Then the reported preamble and postamble match the default post-processor preset lines
    And the preamble and postamble source is reported as inherited-from-post

  @ignore
  Scenario: Updating preamble and postamble on a custom machine definition overrides emitted G-code headers and footers
    Given a custom machine profile with customized preamble and postamble G-code lines
    And a pure-2d setup assigned to that custom machine with a facing operation
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the emitted G-code program starts with the custom machine preamble lines
    And the emitted G-code program ends with the custom machine postamble lines

  @ignore
  Scenario: Resetting custom preamble and postamble on a custom machine definition restores the post-processor defaults
    Given a custom machine profile with customized preamble and postamble G-code lines
    When I reset the custom machine preamble and postamble to post defaults
    Then the reported preamble and postamble match the default post-processor preset lines
    And the preamble and postamble source is reported as inherited-from-post

  @ignore
  Scenario: Attempting to edit preamble or postamble directly on a built-in machine definition is rejected
    Given a built-in read-only machine profile
    When I attempt to set custom preamble and postamble lines on the built-in machine profile
    Then the machine profile update is rejected as built-in-read-only

  @ignore
  Scenario: Switching a custom machine with uncustomized preamble to a different post-processor adopts the new post-processor defaults
    Given a custom machine profile whose preamble and postamble inherit from its current post-processor
    When I switch the custom machine default post-processor to an alternate post-processor preset
    Then the custom machine default post-processor updates to the alternate preset
    And the reported preamble and postamble match the alternate post-processor preset lines

  @ignore
  Scenario: Switching a custom machine with customized preamble to a different post-processor without a divergence policy returns a divergence prompt
    Given a custom machine profile with customized preamble and postamble G-code lines
    When I switch the custom machine default post-processor without a divergence policy
    Then the machine switch reports a preamble-postamble-divergence confirmation requirement
    And the custom machine retains its previous default post-processor and custom G-code lines

  @ignore
  Scenario Outline: Switching a custom machine with customized preamble using <policy> policy resolves the preamble divergence
    Given a custom machine profile with customized preamble and postamble G-code lines
    When I switch the custom machine default post-processor with <policy> divergence policy
    Then the custom machine default post-processor updates to the alternate preset
    And the effective preamble and postamble match the <policy> divergence outcome

    Examples:
      | policy    |
      | keep      |
      | overwrite |

  @ignore
  Scenario: Explicit post-processor override during G-code posting bypasses custom machine preamble and postamble overrides
    Given a custom machine profile with customized preamble and postamble G-code lines
    And a pure-2d setup assigned to that custom machine with a facing operation
    When I generate toolpaths for the setup
    And I post G-code using an explicit alternate post-processor override
    Then the emitted G-code program uses the alternate post-processor preamble lines
    And the emitted G-code program omits the custom machine preamble override lines

  @ignore
  Scenario: Loading a portable shop directory resolves linked external machine and post-processor files
    Given a portable project directory linking an external machine file and an external post-processor file
    When I load the portable project and post G-code for the setup
    Then the loaded project resolves the external machine file definition
    And the emitted G-code program uses the linked external post-processor dialect and custom preamble

  @ignore
  Scenario Outline: Rejecting ambiguous dual preset identifier and external file reference in <surface_case>
    Given a configuration specifying both a preset identifier and an external file path for <surface_case>
    When I validate or execute the <surface_case> reference configuration
    Then the reference configuration is rejected with an ambiguous-profile-reference error

    Examples:
      | surface_case              |
      | project-machine-toml      |
      | setup-post-toml           |
      | machine-default-post-toml |
      | machine-rotary-post-toml  |
      | cli-mutually-exclusive    |
      | mcp-mutually-exclusive    |

  @ignore
  Scenario Outline: Rejecting invalid profile reference crossing the preset identifier and file path boundary for <fault_case>
    Given a profile reference payload with <fault_case>
    When I validate the profile reference payload
    Then the profile reference validation is rejected with a <fault_case> error

    Examples:
      | fault_case                     |
      | path-in-preset-id              |
      | wrong-extension-in-post-file   |
      | wrong-extension-in-machine-file |
      | parent-traversal-in-file-ref   |

  @ignore
  Scenario Outline: Loading a project with a missing external <target_kind> file reports a file-not-found error
    Given a project referencing a missing external <target_kind> file path
    When I load and resolve profiles for the project
    Then profile resolution fails with a missing-external-profile-file error for <target_kind>

    Examples:
      | target_kind  |
      | machine-file |
      | post-file    |

  @ignore
  Scenario: Project-local custom profile overrides a same-named user-config profile without shadowing built-in presets
    Given a custom profile present in both user config and the project directory with distinct settings
    When I resolve the custom profile from the project directory
    Then the resolved custom profile uses the project-local profile settings
    And built-in presets with reserved identifiers remain unmodified

  @ignore
  Scenario: Packing a project with linked external machine and post-processor files embeds transitive profile files in a chipz archive
    Given a portable project directory linking an external machine file and an external post-processor file
    When I pack the portable project into a chipz archive
    Then the chipz archive contains the embedded machine definition file under machines
    And the chipz archive contains the transitively embedded post-processor file under posts

  @ignore
  Scenario: Unpacking a chipz archive with transitive machine and post-processor files posts matching G-code on an isolated workstation
    Given a packed chipz archive containing transitive external machine and post-processor files
    When I unpack the chipz archive in an isolated directory and post G-code
    Then the unpacked project resolves both the embedded machine file and embedded post-processor file
    And the emitted G-code program matches the portable custom preamble and post-processor dialect

  @ignore
  Scenario: Unpacking a chipz archive with zip-slip traversal in a machine or post-processor reference is rejected
    Given a tampered chipz archive whose machine reference escapes the archive root via parent traversal
    When I attempt to unpack the tampered chipz archive
    Then archive unpacking is rejected with an unsafe-entry-path error
