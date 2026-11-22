Feature: model

  The model in model/*.toml and the honesty meta-gate that reads it.

  @CM-01 @build
  Scenario: The model in model/*.toml is self-consistent, and the committed CONFORMANCE.md is exactly its rendering, listing every registered ID
    Given the committed model/*.toml and CONFORMANCE.md
    When the suite exercises CM-01
    Then the model checks clean and CONFORMANCE.md is its rendering

  @CM-02 @build
  Scenario: Every registered ID is unique and well formed, is tagged in exactly one scenario of its suite with its level, and has a test named for it; every scenario and test names a registered ID; and the honesty meta-gate reports each of these defects when it is planted
    Given the register, the feature suites and the workspace's test names
    When the suite exercises CM-02
    Then every ID has one scenario in its suite and a test, and every scenario and test names a registered ID
    And each planted defect is reported by the meta-gate

  @CM-03 @build
  Scenario: Every some-true claim cites an authority that has a row in model/authorities.toml, with a citation and either a checksum or a stated reason for its absence
    Given the ledger and model/authorities.toml
    When the suite exercises CM-03
    Then every some-true claim cites an authority with a citation and a checksum or a reason
